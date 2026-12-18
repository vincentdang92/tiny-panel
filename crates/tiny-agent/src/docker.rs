//! Docker access (F5): list / inspect / start / stop / restart / logs / memory.
//!
//! Wraps bollard and converts its models into small, serializable views.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use bollard::container::LogOutput;
use bollard::models::{
    ContainerInspectResponse, ContainerMemoryStats, ContainerSummary, EventMessage, MountPoint,
    PortSummary, SystemDataUsageResponse,
};
use bollard::query_parameters::{
    EventsOptionsBuilder, ListContainersOptionsBuilder, ListVolumesOptions, LogsOptionsBuilder,
    PruneBuildOptionsBuilder, PruneImagesOptionsBuilder, RestartContainerOptionsBuilder,
    StatsOptionsBuilder, StopContainerOptionsBuilder,
};
use bollard::Docker;
use futures_util::future::join_all;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tiny_core::diagnose::DiagnosticContext;
use tiny_core::redact::redact_env_value;
use tokio::sync::mpsc;

pub const MAX_TAIL: usize = 5000;
const STOP_TIMEOUT_SECS: i32 = 10;

#[derive(Debug)]
pub enum DockerError {
    Unavailable(String),
    NotFound(String),
    InvalidRef(String),
    Api(String),
}

impl fmt::Display for DockerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(e) => write!(f, "Không kết nối được Docker ({e})"),
            Self::NotFound(e) => write!(f, "Không tìm thấy container ({e})"),
            Self::InvalidRef(r) => write!(f, "Tên/ID container không hợp lệ: {r:?}"),
            Self::Api(e) => write!(f, "Docker trả lỗi: {e}"),
        }
    }
}

impl std::error::Error for DockerError {}

impl From<bollard::errors::Error> for DockerError {
    fn from(e: bollard::errors::Error) -> Self {
        use bollard::errors::Error as E;
        match e {
            E::DockerResponseServerError {
                status_code: 404,
                message,
            } => Self::NotFound(message),
            E::DockerResponseServerError {
                status_code,
                message,
            } => Self::Api(format!("HTTP {status_code}: {message}")),
            other => {
                let msg = other.to_string();
                let lower = msg.to_lowercase();
                let connect = [
                    "socket",
                    "connect",
                    "no such file",
                    "permission denied",
                    "refused",
                    "pipe",
                ]
                .iter()
                .any(|k| lower.contains(k));
                if connect {
                    Self::Unavailable(msg)
                } else {
                    Self::Api(msg)
                }
            }
        }
    }
}

/// Container names/IDs are passed into Docker API URLs: allow only
/// `[A-Za-z0-9][A-Za-z0-9_.-]{0,127}`.
pub const COMPOSE_PROJECT_LABEL: &str = "com.docker.compose.project";

/// Decides whether a volume belongs to `stack`. The Compose project label is authoritative:
/// a name prefix alone would let stack `app` claim `app_2_data` of stack `app_2`.
/// The `<stack>_` prefix is only trusted for volumes without any project label.
pub fn volume_belongs_to_stack(name: &str, project: Option<&str>, stack: &str) -> bool {
    match project {
        Some(p) => p == stack,
        None => name
            .strip_prefix(stack)
            .is_some_and(|rest| rest.starts_with('_') && rest.len() > 1),
    }
}

pub fn validate_ref(r: &str) -> Result<(), DockerError> {
    let mut chars = r.chars();
    let ok = r.len() <= 128
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    if ok {
        Ok(())
    } else {
        Err(DockerError::InvalidRef(r.to_string()))
    }
}

fn short_id(id: &str) -> String {
    id.chars().take(12).collect()
}

/// Untagged images come back as `sha256:<64 hex>`; shorten like the Docker CLI.
fn display_image(image: &str) -> String {
    match image.strip_prefix("sha256:") {
        Some(hash) => format!("sha256:{}", short_id(hash)),
        None => image.to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
}

impl FromStr for Action {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "start" => Ok(Self::Start),
            "stop" => Ok(Self::Stop),
            "restart" => Ok(Self::Restart),
            other => Err(format!("Thao tác không hỗ trợ: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MountView {
    pub kind: String,
    pub name: Option<String>,
    pub source: String,
    pub destination: String,
    pub rw: bool,
}

fn extract_mounts(raw: Option<Vec<MountPoint>>) -> Vec<MountView> {
    let mut out: Vec<MountView> = raw
        .unwrap_or_default()
        .into_iter()
        .filter_map(|m| {
            let dest = m.destination?;
            let kind = m
                .typ
                .map(|t| t.to_string().to_ascii_lowercase())
                .unwrap_or_else(|| "volume".into());
            Some(MountView {
                kind,
                name: m.name.filter(|s| !s.is_empty()),
                source: m.source.unwrap_or_default(),
                destination: dest,
                rw: m.rw.unwrap_or(true),
            })
        })
        .collect();
    out.sort_by(|a, b| a.destination.cmp(&b.destination));
    out
}

fn count_persistent(mounts: &[MountView]) -> usize {
    mounts
        .iter()
        .filter(|m| m.kind == "volume" || m.kind == "bind")
        .count()
}

#[derive(Debug, Clone, Serialize)]
pub struct ContainerView {
    pub id: String,
    pub short_id: String,
    pub name: String,
    pub image: String,
    /// running, exited, restarting, paused, created, dead...
    pub state: String,
    /// Human status from Docker, e.g. "Up 3 hours (healthy)".
    pub status: String,
    pub created: i64,
    pub ports: Vec<String>,
    pub compose_project: Option<String>,
    /// Working-set memory in bytes (running containers only).
    pub mem_usage: Option<u64>,
    pub mount_count: usize,
}

fn format_port_summary(p: &PortSummary) -> String {
    let proto = p
        .typ
        .as_ref()
        .map(|t| t.to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "tcp".into());
    match p.public_port {
        Some(public) => format!(
            "{}:{public}->{}/{proto}",
            p.ip.as_deref().unwrap_or("0.0.0.0"),
            p.private_port
        ),
        None => format!("{}/{proto}", p.private_port),
    }
}

impl ContainerView {
    pub fn from_summary(s: ContainerSummary) -> Self {
        let id = s.id.unwrap_or_default();
        let name = s
            .names
            .as_ref()
            .and_then(|n| n.first())
            .map(|n| n.trim_start_matches('/').to_string())
            .unwrap_or_else(|| short_id(&id));
        let compose_project = s
            .labels
            .as_ref()
            .and_then(|l| l.get("com.docker.compose.project"))
            .cloned();
        let mut ports: Vec<String> = s
            .ports
            .unwrap_or_default()
            .iter()
            .map(format_port_summary)
            .collect();
        ports.sort();
        ports.dedup();
        let mount_count = count_persistent(&extract_mounts(s.mounts));
        Self {
            short_id: short_id(&id),
            id,
            name,
            image: display_image(&s.image.unwrap_or_default()),
            state: s.state.map(|st| st.to_string()).unwrap_or_default(),
            status: s.status.unwrap_or_default(),
            created: s.created.unwrap_or(0),
            ports,
            compose_project,
            mem_usage: None,
            mount_count,
        }
    }

    pub fn is_running(&self) -> bool {
        self.state == "running"
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvVar {
    pub key: String,
    /// Already redacted for sensitive keys / patterns.
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContainerDetail {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub health: Option<String>,
    pub exit_code: Option<i64>,
    pub oom_killed: bool,
    pub error: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub restart_count: i64,
    pub restart_policy: Option<String>,
    pub mem_limit: Option<u64>,
    pub env: Vec<EnvVar>,
    pub ports: Vec<String>,
    pub networks: Vec<String>,
    pub mounts: Vec<MountView>,
}

impl ContainerDetail {
    pub fn from_inspect(r: ContainerInspectResponse) -> Self {
        let state = r.state.unwrap_or_default();
        let config = r.config.unwrap_or_default();
        let host = r.host_config.unwrap_or_default();
        let net = r.network_settings.unwrap_or_default();
        let mounts = extract_mounts(r.mounts);

        let env = config
            .env
            .unwrap_or_default()
            .iter()
            .map(|kv| match kv.split_once('=') {
                Some((k, v)) => EnvVar {
                    key: k.to_string(),
                    value: redact_env_value(k, v),
                },
                None => EnvVar {
                    key: kv.clone(),
                    value: String::new(),
                },
            })
            .collect();

        let mut ports: Vec<String> = Vec::new();
        for (container_port, bindings) in net.ports.unwrap_or_default() {
            match bindings {
                Some(list) if !list.is_empty() => {
                    for b in list {
                        ports.push(format!(
                            "{}:{}->{container_port}",
                            b.host_ip
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .unwrap_or("0.0.0.0"),
                            b.host_port.as_deref().unwrap_or("?"),
                        ));
                    }
                }
                _ => ports.push(container_port),
            }
        }
        ports.sort();
        ports.dedup();

        let mut networks: Vec<String> = net.networks.unwrap_or_default().into_keys().collect();
        networks.sort();

        let id = r.id.unwrap_or_default();
        Self {
            name: r
                .name
                .map(|n| n.trim_start_matches('/').to_string())
                .unwrap_or_else(|| short_id(&id)),
            id,
            image: config.image.or(r.image).unwrap_or_default(),
            state: state.status.map(|s| s.to_string()).unwrap_or_default(),
            health: state
                .health
                .and_then(|h| h.status)
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty()),
            exit_code: state.exit_code,
            oom_killed: state.oom_killed.unwrap_or(false),
            error: state.error.filter(|e| !e.is_empty()),
            started_at: state.started_at,
            finished_at: state.finished_at,
            restart_count: r.restart_count.unwrap_or(0),
            restart_policy: host
                .restart_policy
                .and_then(|p| p.name)
                .map(|n| n.to_string())
                .filter(|s| !s.is_empty()),
            mem_limit: host.memory.filter(|m| *m > 0).map(|m| m as u64),
            env,
            ports,
            networks,
            mounts,
        }
    }
}

/// Working set like `docker stats`: usage minus inactive page cache.
pub fn mem_from_stats(m: Option<&ContainerMemoryStats>) -> u64 {
    let Some(m) = m else { return 0 };
    let usage = m.usage.unwrap_or(0);
    let inactive = m
        .stats
        .as_ref()
        .and_then(|s| {
            s.get("inactive_file")
                .or_else(|| s.get("total_inactive_file"))
        })
        .copied()
        .unwrap_or(0);
    usage.saturating_sub(inactive)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogLine {
    /// "stdout" or "stderr".
    pub stream: &'static str,
    pub text: String,
}

pub fn split_log_output(out: &LogOutput) -> Vec<LogLine> {
    let stream = match out {
        LogOutput::StdErr { .. } => "stderr",
        _ => "stdout",
    };
    String::from_utf8_lossy(out.as_ref())
        .lines()
        .map(|l| LogLine {
            stream,
            text: l.trim_end_matches('\r').to_string(),
        })
        .collect()
}

#[derive(Clone)]
pub struct DockerService {
    client: Result<Docker, String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct UsageBucket {
    pub total_count: u64,
    pub active_count: u64,
    pub total_bytes: u64,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrphanVolume {
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CleanPreview {
    pub containers: UsageBucket,
    pub images: UsageBucket,
    pub build_cache: UsageBucket,
    pub volumes: UsageBucket,
    /// Volumes with RefCount == 0; listed for info only, NEVER auto-deleted.
    pub orphan_volumes: Vec<OrphanVolume>,
    /// Containers + images + build cache (never includes volumes).
    pub reclaimable_total_bytes: u64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct CleanOptions {
    #[serde(default = "default_true")]
    pub containers: bool,
    #[serde(default = "default_true")]
    pub images: bool,
    #[serde(default = "default_true")]
    pub build_cache: bool,
}

impl Default for CleanOptions {
    fn default() -> Self {
        Self {
            containers: true,
            images: true,
            build_cache: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CleanResult {
    pub containers_deleted: usize,
    pub images_deleted: usize,
    pub caches_deleted: usize,
    pub reclaimed_bytes: u64,
}

pub fn preview_from_df(df: SystemDataUsageResponse) -> CleanPreview {
    let bucket =
        |total_c: Option<i64>, active_c: Option<i64>, total_s: Option<i64>, recl: Option<i64>| {
            UsageBucket {
                total_count: total_c.unwrap_or(0).max(0) as u64,
                active_count: active_c.unwrap_or(0).max(0) as u64,
                total_bytes: total_s.unwrap_or(0).max(0) as u64,
                reclaimable_bytes: recl.unwrap_or(0).max(0) as u64,
            }
        };
    let containers = df
        .container_usage
        .map(|u| bucket(u.total_count, u.active_count, u.total_size, u.reclaimable))
        .unwrap_or_default();
    let images = df
        .image_usage
        .map(|u| bucket(u.total_count, u.active_count, u.total_size, u.reclaimable))
        .unwrap_or_default();
    let build_cache = df
        .build_cache_usage
        .map(|u| bucket(u.total_count, u.active_count, u.total_size, u.reclaimable))
        .unwrap_or_default();

    let mut orphan_volumes = Vec::new();
    let volumes = match df.volume_usage {
        Some(u) => {
            for item in u.items.unwrap_or_default() {
                let ref_count = item
                    .get("UsageData")
                    .and_then(|d| d.get("RefCount"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                if ref_count <= 0 {
                    if let Some(name) = item.get("Name").and_then(|v| v.as_str()) {
                        let size = item
                            .get("UsageData")
                            .and_then(|d| d.get("Size"))
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0)
                            .max(0) as u64;
                        orphan_volumes.push(OrphanVolume {
                            name: name.to_string(),
                            size_bytes: size,
                        });
                    }
                }
            }
            bucket(u.total_count, u.active_count, u.total_size, u.reclaimable)
        }
        None => UsageBucket::default(),
    };

    let reclaimable_total_bytes =
        containers.reclaimable_bytes + images.reclaimable_bytes + build_cache.reclaimable_bytes;

    CleanPreview {
        containers,
        images,
        build_cache,
        volumes,
        orphan_volumes,
        reclaimable_total_bytes,
    }
}

impl DockerService {
    /// Uses `DOCKER_HOST` or the platform default socket / named pipe.
    /// Does not connect yet; errors surface on first call.
    pub fn connect() -> Self {
        Self {
            client: Docker::connect_with_local_defaults().map_err(|e| e.to_string()),
        }
    }

    #[cfg(test)]
    pub fn unavailable(reason: &str) -> Self {
        Self {
            client: Err(reason.to_string()),
        }
    }

    fn client(&self) -> Result<&Docker, DockerError> {
        self.client
            .as_ref()
            .map_err(|e| DockerError::Unavailable(e.clone()))
    }

    pub async fn ping(&self) -> Result<(), DockerError> {
        self.client()?.ping().await?;
        Ok(())
    }

    pub fn events_stream(
        &self,
    ) -> Result<
        impl futures_util::Stream<Item = Result<EventMessage, bollard::errors::Error>>,
        DockerError,
    > {
        let filters = HashMap::from([
            ("type", vec!["container"]),
            ("event", vec!["die", "oom", "start"]),
        ]);
        let opts = EventsOptionsBuilder::new().filters(&filters).build();
        Ok(self.client()?.events(Some(opts)))
    }

    pub async fn list(&self, with_memory: bool) -> Result<Vec<ContainerView>, DockerError> {
        let opts = ListContainersOptionsBuilder::new().all(true).build();
        let summaries = self.client()?.list_containers(Some(opts)).await?;
        let mut views: Vec<ContainerView> = summaries
            .into_iter()
            .map(ContainerView::from_summary)
            .collect();

        if with_memory {
            let mems = join_all(views.iter().map(|v| async move {
                if v.is_running() {
                    self.memory_usage(&v.id).await.ok()
                } else {
                    None
                }
            }))
            .await;
            for (v, m) in views.iter_mut().zip(mems) {
                v.mem_usage = m;
            }
        }

        views.sort_by(|a, b| {
            (!a.is_running())
                .cmp(&!b.is_running())
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(views)
    }

    pub async fn inspect(&self, id: &str) -> Result<ContainerDetail, DockerError> {
        validate_ref(id)?;
        let r = self.client()?.inspect_container(id, None).await?;
        Ok(ContainerDetail::from_inspect(r))
    }

    pub async fn memory_usage(&self, id: &str) -> Result<u64, DockerError> {
        validate_ref(id)?;
        let opts = StatsOptionsBuilder::new()
            .stream(false)
            .one_shot(true)
            .build();
        let mut stream = Box::pin(self.client()?.stats(id, Some(opts)));
        match stream.next().await {
            Some(Ok(st)) => Ok(mem_from_stats(st.memory_stats.as_ref())),
            Some(Err(e)) => Err(e.into()),
            None => Err(DockerError::Api("không có dữ liệu stats".into())),
        }
    }

    pub async fn action(&self, id: &str, action: Action) -> Result<(), DockerError> {
        validate_ref(id)?;
        let c = self.client()?;
        match action {
            Action::Start => c.start_container(id, None).await?,
            Action::Stop => {
                let opts = StopContainerOptionsBuilder::new()
                    .t(STOP_TIMEOUT_SECS)
                    .build();
                c.stop_container(id, Some(opts)).await?
            }
            Action::Restart => {
                let opts = RestartContainerOptionsBuilder::new()
                    .t(STOP_TIMEOUT_SECS)
                    .build();
                c.restart_container(id, Some(opts)).await?
            }
        }
        Ok(())
    }

    /// Streams log lines through a channel. The background task stops when
    /// the receiver is dropped or the log stream ends (`follow = false`).
    pub fn spawn_logs(
        &self,
        id: &str,
        tail: usize,
        follow: bool,
    ) -> Result<mpsc::Receiver<Result<LogLine, DockerError>>, DockerError> {
        validate_ref(id)?;
        let client = self.client()?.clone();
        let id = id.to_string();
        let tail = tail.clamp(1, MAX_TAIL).to_string();
        let (tx, rx) = mpsc::channel(256);

        tokio::spawn(async move {
            let opts = LogsOptionsBuilder::new()
                .stdout(true)
                .stderr(true)
                .follow(follow)
                .tail(&tail)
                .build();
            let mut stream = Box::pin(client.logs(&id, Some(opts)));
            loop {
                tokio::select! {
                    _ = tx.closed() => return,
                    item = stream.next() => match item {
                        None => return,
                        Some(Ok(out)) => {
                            for line in split_log_output(&out) {
                                if tx.send(Ok(line)).await.is_err() {
                                    return;
                                }
                            }
                        }
                        Some(Err(e)) => {
                            let _ = tx.send(Err(e.into())).await;
                            return;
                        }
                    }
                }
            }
        });
        Ok(rx)
    }

    pub async fn tail_logs(&self, id: &str, tail: usize) -> Result<Vec<LogLine>, DockerError> {
        let mut rx = self.spawn_logs(id, tail, false)?;
        let mut lines = Vec::new();
        while let Some(item) = rx.recv().await {
            lines.push(item?);
        }
        Ok(lines)
    }

    /// Inspects a container + grabs its last logs and wraps everything into a
    /// redacted [`DiagnosticContext`] ready for the AI doctor.
    pub async fn diagnostic_context(&self, id: &str) -> Result<DiagnosticContext, DockerError> {
        validate_ref(id)?;
        let raw = self.client()?.inspect_container(id, None).await?;
        let raw_env: Vec<String> = raw
            .config
            .as_ref()
            .and_then(|c| c.env.clone())
            .unwrap_or_default();
        let detail = ContainerDetail::from_inspect(raw);
        let mem_usage = if detail.state == "running" {
            self.memory_usage(&detail.id).await.ok()
        } else {
            None
        };
        let log_text = match self.tail_logs(&detail.id, 400).await {
            Ok(lines) => lines
                .into_iter()
                .map(|l| {
                    if l.stream == "stderr" {
                        format!("[stderr] {}", l.text)
                    } else {
                        l.text
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Err(_) => String::new(),
        };

        let mut b = DiagnosticContext::builder(detail.name, detail.image)
            .oom_killed(detail.oom_killed)
            .restart_count(detail.restart_count.max(0) as u64)
            .memory(detail.mem_limit, mem_usage)
            .env_raw(raw_env.iter().map(|s| s.as_str()))
            .ports(detail.ports)
            .networks(detail.networks)
            .log(log_text);
        if let Some(code) = detail.exit_code {
            b = b.exit_code(code);
        }
        Ok(b.build())
    }

    pub async fn clean_preview(&self) -> Result<CleanPreview, DockerError> {
        let df = self.client()?.df(None).await?;
        Ok(preview_from_df(df))
    }

    /// Prunes stopped containers, unused images and/or build cache.
    /// NEVER prunes volumes (prevents accidental data loss).
    pub async fn clean_run(&self, opts: CleanOptions) -> Result<CleanResult, DockerError> {
        let c = self.client()?;
        let mut res = CleanResult::default();

        if opts.containers {
            let r = c.prune_containers(None).await?;
            res.containers_deleted = r.containers_deleted.map_or(0, |v| v.len());
            res.reclaimed_bytes += r.space_reclaimed.unwrap_or(0).max(0) as u64;
        }
        if opts.images {
            let filters = HashMap::from([("dangling", vec!["false"])]);
            let o = PruneImagesOptionsBuilder::new().filters(&filters).build();
            let r = c.prune_images(Some(o)).await?;
            res.images_deleted = r
                .images_deleted
                .map_or(0, |v| v.iter().filter(|i| i.deleted.is_some()).count());
            res.reclaimed_bytes += r.space_reclaimed.unwrap_or(0).max(0) as u64;
        }
        if opts.build_cache {
            let o = PruneBuildOptionsBuilder::new().all(true).build();
            let r = c.prune_build(Some(o)).await?;
            res.caches_deleted = r.caches_deleted.map_or(0, |v| v.len());
            res.reclaimed_bytes += r.space_reclaimed.unwrap_or(0).max(0) as u64;
        }
        Ok(res)
    }

    /// Resolves `host_ip:host_port` (if published) or `container_ip:port` on
    /// Docker's bridge network so Caddy can proxy to the container.
    pub async fn resolve_upstream(&self, id: &str, port: u16) -> Result<String, DockerError> {
        validate_ref(id)?;
        let raw = self.client()?.inspect_container(id, None).await?;
        let net = raw.network_settings.unwrap_or_default();
        let tcp_key = format!("{port}/tcp");
        if let Some(Some(bindings)) = net.ports.as_ref().and_then(|p| p.get(&tcp_key)) {
            if let Some(b) = bindings.first() {
                if let Some(hp) = b.host_port.as_deref().filter(|s| !s.is_empty()) {
                    let ip = b
                        .host_ip
                        .as_deref()
                        .filter(|s| !s.is_empty() && *s != "0.0.0.0" && *s != "::")
                        .unwrap_or("127.0.0.1");
                    return Ok(format!("{ip}:{hp}"));
                }
            }
        }
        if let Some(networks) = net.networks {
            for ep in networks.values() {
                if let Some(ip) = ep.ip_address.as_deref().filter(|s| !s.is_empty()) {
                    return Ok(format!("{ip}:{port}"));
                }
            }
        }
        Err(DockerError::Api(format!(
            "Container '{id}' không có port {port} được mở hoặc chưa chạy trên mạng Docker"
        )))
    }

    /// Lists Docker volumes belonging to a compose stack (`com.docker.compose.project` label
    /// or `<stack>_` prefix), returning validated volume names.
    /// Every volume on the host with its Compose project label (if any).
    pub async fn volume_projects(
        &self,
    ) -> Result<std::collections::HashMap<String, Option<String>>, DockerError> {
        let resp = self
            .client()?
            .list_volumes(None::<ListVolumesOptions>)
            .await?;
        Ok(resp
            .volumes
            .unwrap_or_default()
            .into_iter()
            .map(|v| {
                let project = v.labels.get(COMPOSE_PROJECT_LABEL).cloned();
                (v.name, project)
            })
            .collect())
    }

    pub async fn stack_volumes(&self, stack: &str) -> Result<Vec<String>, DockerError> {
        let mut vols: Vec<String> = self
            .volume_projects()
            .await?
            .into_iter()
            .filter(|(name, project)| {
                validate_ref(name).is_ok()
                    && volume_belongs_to_stack(name, project.as_deref(), stack)
            })
            .map(|(name, _)| name)
            .collect();
        vols.sort();
        Ok(vols)
    }

    /// Pauses running containers of `stack` and returns their IDs so the caller can unpause them.
    pub async fn pause_stack(&self, stack: &str) -> Vec<String> {
        let Ok(c) = self.client() else {
            return Vec::new();
        };
        let Ok(list) = self.list(false).await else {
            return Vec::new();
        };
        let mut paused = Vec::new();
        for item in list {
            if item.compose_project.as_deref() == Some(stack)
                && item.is_running()
                && c.pause_container(&item.id).await.is_ok()
            {
                paused.push(item.id);
            }
        }
        paused
    }

    pub async fn unpause_containers(&self, ids: &[String]) {
        let Ok(c) = self.client() else {
            return;
        };
        for id in ids {
            let _ = c.unpause_container(id).await;
        }
    }

    /// Maps image tag -> pinned repo digest (`repo@sha256:...`) for running containers in `stack`.
    pub async fn stack_image_digests(&self, stack: &str) -> HashMap<String, String> {
        let mut map = HashMap::new();
        let Ok(c) = self.client() else {
            return map;
        };
        let Ok(list) = self.list(false).await else {
            return map;
        };
        for item in list {
            if item.compose_project.as_deref() != Some(stack) {
                continue;
            }
            if let Ok(info) = c.inspect_image(&item.image).await {
                if let Some(digests) = info.repo_digests {
                    if let Some(first) = digests.first() {
                        if first.contains("@sha256:") {
                            map.insert(item.image, first.clone());
                        }
                    }
                }
            }
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bollard::models::{ContainerConfig, ContainerState, HostConfig};
    use std::collections::HashMap;

    #[test]
    fn volume_ownership_uses_compose_label() {
        // Labelled: only the project label counts, never the name prefix.
        assert!(volume_belongs_to_stack("app_data", Some("app"), "app"));
        assert!(!volume_belongs_to_stack("app_2_data", Some("app_2"), "app"));
        assert!(!volume_belongs_to_stack("app_data", Some("other"), "app"));
        assert!(volume_belongs_to_stack("custom-name", Some("app"), "app"));
        // Unlabelled (or not created yet): fall back to the `<stack>_` prefix.
        assert!(volume_belongs_to_stack("app_data", None, "app"));
        assert!(!volume_belongs_to_stack("app", None, "app"));
        assert!(!volume_belongs_to_stack("app_", None, "app"));
        assert!(!volume_belongs_to_stack("apple_data", None, "app"));
        assert!(!volume_belongs_to_stack("postgres_data", None, "app"));
    }

    #[test]
    fn refs() {
        assert!(validate_ref("api").is_ok());
        assert!(validate_ref("my_app-1.web").is_ok());
        assert!(validate_ref("3f2a9c").is_ok());
        for bad in ["", "-x", "../etc", "a/b", "a b", "a?b=1", &"a".repeat(129)] {
            assert!(validate_ref(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn untagged_image_is_shortened() {
        assert_eq!(
            display_image("sha256:ea32964c4e45b45d73b0788f"),
            "sha256:ea32964c4e45"
        );
        assert_eq!(display_image("node:20"), "node:20");
    }

    #[test]
    fn actions_parse() {
        assert_eq!("restart".parse::<Action>(), Ok(Action::Restart));
        assert!("rm".parse::<Action>().is_err());
    }

    #[test]
    fn summary_to_view() {
        let s = ContainerSummary {
            id: Some("0123456789abcdef".into()),
            names: Some(vec!["/api".into()]),
            image: Some("node:20".into()),
            status: Some("Up 2 hours".into()),
            ports: Some(vec![
                PortSummary {
                    ip: Some("0.0.0.0".into()),
                    private_port: 3000,
                    public_port: Some(8080),
                    ..Default::default()
                },
                PortSummary {
                    private_port: 9229,
                    ..Default::default()
                },
            ]),
            labels: Some(HashMap::from([(
                "com.docker.compose.project".to_string(),
                "shop".to_string(),
            )])),
            mounts: Some(vec![MountPoint {
                typ: Some("volume".into()),
                name: Some("wp_html".into()),
                source: Some("/var/lib/docker/volumes/wp_html/_data".into()),
                destination: Some("/var/www/html".into()),
                rw: Some(true),
                ..Default::default()
            }]),
            ..Default::default()
        };
        let v = ContainerView::from_summary(s);
        assert_eq!(v.name, "api");
        assert_eq!(v.short_id, "0123456789ab");
        assert_eq!(v.compose_project.as_deref(), Some("shop"));
        assert_eq!(v.mount_count, 1);
        assert_eq!(v.ports.len(), 2);
        assert!(v.ports.iter().any(|p| p.starts_with("0.0.0.0:8080->3000/")));
    }

    #[test]
    fn inspect_to_detail_redacts_env() {
        let r = ContainerInspectResponse {
            id: Some("abc".into()),
            name: Some("/worker".into()),
            restart_count: Some(4),
            state: Some(ContainerState {
                exit_code: Some(137),
                oom_killed: Some(true),
                ..Default::default()
            }),
            config: Some(ContainerConfig {
                image: Some("python:3.12".into()),
                env: Some(vec!["DB_PASSWORD=hunter2".into(), "PORT=3000".into()]),
                ..Default::default()
            }),
            host_config: Some(HostConfig {
                memory: Some(256 * 1024 * 1024),
                ..Default::default()
            }),
            mounts: Some(vec![MountPoint {
                typ: Some("bind".into()),
                source: Some("/srv/site".into()),
                destination: Some("/var/www/html".into()),
                rw: Some(true),
                ..Default::default()
            }]),
            ..Default::default()
        };
        let d = ContainerDetail::from_inspect(r);
        assert_eq!(d.name, "worker");
        assert_eq!(d.exit_code, Some(137));
        assert!(d.oom_killed);
        assert_eq!(d.restart_count, 4);
        assert_eq!(d.mem_limit, Some(256 * 1024 * 1024));
        assert_eq!(d.env[0].value, tiny_core::redact::REDACTED);
        assert_eq!(d.env[1].value, "3000");
        assert_eq!(d.mounts.len(), 1);
        assert_eq!(d.mounts[0].kind, "bind");
        assert_eq!(d.mounts[0].source, "/srv/site");
        assert_eq!(d.mounts[0].destination, "/var/www/html");
    }

    #[test]
    fn memory_working_set() {
        let m = ContainerMemoryStats {
            usage: Some(1000),
            stats: Some(HashMap::from([("inactive_file".to_string(), 300u64)])),
            ..Default::default()
        };
        assert_eq!(mem_from_stats(Some(&m)), 700);
        assert_eq!(mem_from_stats(None), 0);
    }

    #[test]
    fn log_splitting() {
        let out = LogOutput::StdErr {
            message: "a\r\nb\n".into(),
        };
        let lines = split_log_output(&out);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].stream, "stderr");
        assert_eq!(lines[0].text, "a");
    }

    #[tokio::test]
    async fn unavailable_docker_is_reported() {
        let d = DockerService::unavailable("no socket");
        assert!(matches!(
            d.list(false).await,
            Err(DockerError::Unavailable(_))
        ));
    }

    #[test]
    fn clean_preview_excludes_volumes_from_reclaimable_total() {
        use bollard::models::{
            BuildCacheDiskUsage, ContainersDiskUsage, ImagesDiskUsage, VolumesDiskUsage,
        };
        let df = SystemDataUsageResponse {
            container_usage: Some(ContainersDiskUsage {
                total_count: Some(3),
                active_count: Some(1),
                reclaimable: Some(1000),
                total_size: Some(2000),
                items: None,
            }),
            image_usage: Some(ImagesDiskUsage {
                total_count: Some(4),
                active_count: Some(1),
                reclaimable: Some(5000),
                total_size: Some(9000),
                items: None,
            }),
            build_cache_usage: Some(BuildCacheDiskUsage {
                total_count: Some(2),
                active_count: Some(0),
                reclaimable: Some(3000),
                total_size: Some(3000),
                items: None,
            }),
            volume_usage: Some(VolumesDiskUsage {
                total_count: Some(2),
                active_count: Some(1),
                reclaimable: Some(99999),
                total_size: Some(100000),
                items: Some(vec![
                    serde_json::json!({ "Name": "orphan_vol", "UsageData": { "RefCount": 0, "Size": 99999 } }),
                    serde_json::json!({ "Name": "used_vol", "UsageData": { "RefCount": 1, "Size": 1 } }),
                ]),
            }),
        };
        let p = preview_from_df(df);
        assert_eq!(p.reclaimable_total_bytes, 9000);
        assert_eq!(p.orphan_volumes.len(), 1);
        assert_eq!(p.orphan_volumes[0].name, "orphan_vol");
    }
}
