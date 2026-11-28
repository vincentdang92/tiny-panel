//! Host metrics sampling (F4).
//!
//! A background task samples every [`LIVE_INTERVAL`] and keeps the latest
//! snapshot plus a 24h in-memory history (1 point/minute, ~1440 points).
//! Persisting history to SQLite is planned together with F3 storage.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sysinfo::{Disks, Networks, System};
use tiny_core::format::percent;
use tokio::time::MissedTickBehavior;

pub const LIVE_INTERVAL: Duration = Duration::from_secs(3);
pub const HISTORY_INTERVAL: Duration = Duration::from_secs(60);
pub const HISTORY_CAPACITY: usize = 24 * 60;

#[derive(Debug, Clone, Serialize)]
pub struct DiskUsage {
    pub mount: String,
    pub fs: String,
    pub total: u64,
    pub available: u64,
    pub used_percent: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    /// Unix seconds.
    pub ts: u64,
    pub cpu_percent: f32,
    pub cpu_count: usize,
    pub load_avg: [f64; 3],
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub disks: Vec<DiskUsage>,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
    pub uptime_secs: u64,
}

/// Compact point stored in the 24h history.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct HistoryPoint {
    pub ts: u64,
    pub cpu_percent: f32,
    pub mem_percent: f32,
    pub disk_percent: f32,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
}

impl Snapshot {
    pub fn mem_percent(&self) -> f32 {
        percent(self.mem_used, self.mem_total)
    }

    /// The root filesystem, or the first disk if `/` was not found.
    pub fn root_disk(&self) -> Option<&DiskUsage> {
        self.disks
            .iter()
            .find(|d| d.mount == "/")
            .or(self.disks.first())
    }

    pub fn to_history(&self) -> HistoryPoint {
        HistoryPoint {
            ts: self.ts,
            cpu_percent: self.cpu_percent,
            mem_percent: self.mem_percent(),
            disk_percent: self.root_disk().map_or(0.0, |d| d.used_percent),
            net_rx_bps: self.net_rx_bps,
            net_tx_bps: self.net_tx_bps,
        }
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

const SKIP_FS: &[&str] = &[
    "overlay",
    "tmpfs",
    "devtmpfs",
    "squashfs",
    "ramfs",
    "proc",
    "sysfs",
    "nsfs",
    "fuse.lxcfs",
];
const SKIP_MOUNT_PREFIX: &[&str] = &[
    "/var/lib/docker",
    "/snap",
    "/run",
    "/sys",
    "/proc",
    "/dev",
    "/boot/efi",
];

/// Whether a mount is a real, user-relevant filesystem.
pub fn keep_disk(mount: &str, fs: &str) -> bool {
    if mount == "/" {
        return true;
    }
    if SKIP_FS.contains(&fs) {
        return false;
    }
    !SKIP_MOUNT_PREFIX
        .iter()
        .any(|p| mount == *p || mount.starts_with(&format!("{p}/")))
}

/// Loopback and Docker bridge/veth interfaces would double count traffic.
pub fn is_virtual_iface(name: &str) -> bool {
    name == "lo"
        || name.starts_with("veth")
        || name.starts_with("br-")
        || name.starts_with("docker")
        || name.starts_with("virbr")
}

pub struct Sampler {
    sys: System,
    disks: Disks,
    nets: Networks,
    last: Instant,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        Self {
            sys,
            disks: Disks::new_with_refreshed_list(),
            nets: Networks::new_with_refreshed_list(),
            last: Instant::now(),
        }
    }

    /// Takes a snapshot. CPU % and network rates are averaged since the
    /// previous call, so call it at a steady interval.
    pub fn sample(&mut self) -> Snapshot {
        let elapsed = self.last.elapsed().as_secs_f64().max(0.001);
        self.last = Instant::now();

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.disks.refresh(true);
        self.nets.refresh(true);

        let (rx, tx) = self
            .nets
            .list()
            .iter()
            .filter(|(name, _)| !is_virtual_iface(name))
            .fold((0u64, 0u64), |(r, t), (_, d)| {
                (r + d.received(), t + d.transmitted())
            });

        let mut seen_devices = HashSet::new();
        let disks = self
            .disks
            .list()
            .iter()
            .filter_map(|d| {
                let mount = d.mount_point().to_string_lossy().into_owned();
                let fs = d.file_system().to_string_lossy().into_owned();
                if !keep_disk(&mount, &fs) {
                    return None;
                }
                // Containers bind-mount single files (/etc/hostname, /etc/hosts).
                if !d.mount_point().is_dir() {
                    return None;
                }
                // Bind mounts of the same device show up multiple times.
                if !seen_devices.insert(d.name().to_os_string()) && mount != "/" {
                    return None;
                }
                let total = d.total_space();
                let available = d.available_space();
                Some(DiskUsage {
                    used_percent: percent(total.saturating_sub(available), total),
                    mount,
                    fs,
                    total,
                    available,
                })
            })
            .collect();

        let la = System::load_average();
        Snapshot {
            ts: unix_now(),
            cpu_percent: self.sys.global_cpu_usage(),
            cpu_count: self.sys.cpus().len(),
            load_avg: [la.one, la.five, la.fifteen],
            mem_total: self.sys.total_memory(),
            mem_used: self.sys.used_memory(),
            mem_available: self.sys.available_memory(),
            swap_total: self.sys.total_swap(),
            swap_used: self.sys.used_swap(),
            disks,
            net_rx_bps: (rx as f64 / elapsed) as u64,
            net_tx_bps: (tx as f64 / elapsed) as u64,
            uptime_secs: System::uptime(),
        }
    }
}

#[derive(Default)]
pub struct MetricsStore {
    latest: RwLock<Option<Snapshot>>,
    history: RwLock<VecDeque<HistoryPoint>>,
}

impl MetricsStore {
    pub fn latest(&self) -> Option<Snapshot> {
        self.latest.read().ok().and_then(|g| g.clone())
    }

    pub fn history(&self) -> Vec<HistoryPoint> {
        self.history
            .read()
            .map(|h| h.iter().copied().collect())
            .unwrap_or_default()
    }

    pub fn set_latest(&self, snap: Snapshot) {
        if let Ok(mut g) = self.latest.write() {
            *g = Some(snap);
        }
    }

    pub fn push_history(&self, point: HistoryPoint) {
        if let Ok(mut h) = self.history.write() {
            if h.len() >= HISTORY_CAPACITY {
                h.pop_front();
            }
            h.push_back(point);
        }
    }
}

/// Spawns the sampling loop. Runs for the lifetime of the process.
pub fn spawn_sampler(store: Arc<MetricsStore>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut sampler = Sampler::new();
        let mut tick = tokio::time::interval(LIVE_INTERVAL);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut last_history: Option<Instant> = None;
        loop {
            tick.tick().await;
            let snap = sampler.sample();
            let due = match last_history {
                None => true,
                Some(t) => t.elapsed() >= HISTORY_INTERVAL,
            };
            if due {
                store.push_history(snap.to_history());
                last_history = Some(Instant::now());
            }
            store.set_latest(snap);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_filter() {
        assert!(keep_disk("/", "overlay"));
        assert!(keep_disk("/data", "ext4"));
        assert!(!keep_disk("/run/user/0", "tmpfs"));
        assert!(!keep_disk("/var/lib/docker/overlay2/abc/merged", "ext4"));
        assert!(!keep_disk("/snap/core/1", "squashfs"));
        assert!(keep_disk("/snapshots", "ext4"));
    }

    #[test]
    fn iface_filter() {
        assert!(is_virtual_iface("lo"));
        assert!(is_virtual_iface("veth12ab"));
        assert!(is_virtual_iface("docker0"));
        assert!(is_virtual_iface("br-1a2b"));
        assert!(!is_virtual_iface("eth0"));
        assert!(!is_virtual_iface("ens3"));
    }

    #[test]
    fn history_is_bounded() {
        let store = MetricsStore::default();
        let p = HistoryPoint {
            ts: 0,
            cpu_percent: 0.0,
            mem_percent: 0.0,
            disk_percent: 0.0,
            net_rx_bps: 0,
            net_tx_bps: 0,
        };
        for i in 0..(HISTORY_CAPACITY + 10) {
            store.push_history(HistoryPoint { ts: i as u64, ..p });
        }
        let h = store.history();
        assert_eq!(h.len(), HISTORY_CAPACITY);
        assert_eq!(h[0].ts, 10);
    }

    #[test]
    fn sampler_reads_host() {
        let mut s = Sampler::new();
        let snap = s.sample();
        assert!(snap.mem_total > 0);
        assert!(snap.mem_used <= snap.mem_total);
    }
}
