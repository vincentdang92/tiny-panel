use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use futures_util::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use sysinfo::System;
use tokio::sync::mpsc;

use crate::ai::{self, AiConfigUpdate, AiConfigView};
use crate::alerts::{self, AlertsConfigUpdate, AlertsConfigView};
use crate::assistant::{self, ActionResult, ChatMsg, ChatReply, PlannedAction};
use crate::auth::{self, sha256_hex, RateLimiter, TokenScope, SESSION_COOKIE, SESSION_TTL_SECS};
use crate::backup::{self, BackupRecord};
use crate::caddy;
use crate::commands;
use crate::docker::{
    Action, CleanOptions, CleanPreview, CleanResult, ContainerDetail, ContainerView, DockerError,
    DockerService, LogLine,
};
use crate::guard;
use crate::learn::IncidentTracker;
use crate::mcp::{self, McpContext};
use crate::metrics::{self, HistoryPoint, MetricsStore, Snapshot, LIVE_INTERVAL};
use crate::stacks::{self, AppTemplate, DeploySourceRequest, DeployStackRequest, StackInfo};
use crate::store::{
    now_unix, AlertRecord, ApiTokenRecord, AuditCheck, AuditEntry, Db, DiagnosisRecord,
    DomainRecord, LearnedKbInput, LearnedKbRecord,
};
use crate::ui;

#[derive(Clone)]
pub struct AppState {
    pub metrics: Arc<MetricsStore>,
    pub docker: DockerService,
    pub db: Db,
    pub limiter: Arc<RateLimiter>,
    pub allowed_hosts: Arc<std::sync::RwLock<Vec<String>>>,
    pub base_bind: SocketAddr,
    pub extra_hosts: Vec<String>,
    pub data_dir: Arc<PathBuf>,
    pub secure_cookie: bool,
    pub mode: Arc<std::sync::RwLock<String>>,
    pub learner: IncidentTracker,
}

impl AppState {
    pub fn current_mode(&self) -> String {
        self.mode.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn rebuild_allowed_hosts(&self) {
        let mut extra = self.extra_hosts.clone();
        if let Ok(Some(pd)) = caddy::get_panel_domain(&self.db) {
            extra.push(pd);
        }
        let next = allowed_hosts(self.base_bind, extra);
        *self
            .allowed_hosts
            .write()
            .unwrap_or_else(|p| p.into_inner()) = next;
    }

    pub fn is_host_allowed(&self, host: Option<&str>, origin: Option<&str>) -> bool {
        let hosts = self.allowed_hosts.read().unwrap_or_else(|p| p.into_inner());
        guard::is_allowed(host, origin, &hosts)
    }
}

pub struct ServeOptions {
    pub bind: SocketAddr,
    pub allow_hosts: Vec<String>,
    pub data_dir: PathBuf,
    pub secure_cookie: bool,
    pub mode: String,
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

impl From<DockerError> for ApiError {
    fn from(e: DockerError) -> Self {
        let status = match e {
            DockerError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE,
            DockerError::NotFound(_) => StatusCode::NOT_FOUND,
            DockerError::InvalidRef(_) => StatusCode::BAD_REQUEST,
            DockerError::Api(_) => StatusCode::BAD_GATEWAY,
        };
        Self::new(status, e.to_string())
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!(error = %format!("{e:#}"), "internal error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Lỗi nội bộ, xem log của tiny-agent",
        )
    }
}

/// Hash of the current session token, set by [`require_auth`].
#[derive(Clone)]
struct SessionId(String);

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/api/host", get(host_info))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/password", post(change_password))
        .route("/api/audit", get(list_audit))
        .route("/api/audit/verify", get(verify_audit))
        .route("/api/metrics/live", get(metrics_live))
        .route("/api/metrics/stream", get(metrics_stream))
        .route("/api/metrics/history", get(metrics_history))
        .route("/api/containers", get(list_containers))
        .route("/api/containers/{id}", get(inspect_container))
        .route("/api/containers/{id}/logs", get(container_logs))
        .route("/api/containers/{id}/logs/ws", get(container_logs_ws))
        .route(
            "/api/containers/{id}/actions/{action}",
            post(container_action),
        )
        .route(
            "/api/containers/{id}/diagnose/preview",
            get(diagnose_preview),
        )
        .route("/api/containers/{id}/diagnose", post(diagnose_run))
        .route("/api/containers/{id}/diagnoses", get(diagnose_history))
        .route(
            "/api/settings/ai",
            get(get_ai_settings).put(put_ai_settings),
        )
        .route("/api/settings/ai/test", post(test_ai_settings))
        .route(
            "/api/settings/alerts",
            get(get_alerts_settings).put(put_alerts_settings),
        )
        .route("/api/settings/alerts/test", post(test_alerts_settings))
        .route("/api/settings/mode", axum::routing::put(put_mode_setting))
        .route(
            "/api/settings/panel-domain",
            get(get_panel_domain)
                .post(set_panel_domain)
                .delete(delete_panel_domain),
        )
        .route("/api/settings/entrance/rotate", post(rotate_entrance))
        .route("/api/alerts", get(list_alerts))
        .route("/api/clean/preview", get(clean_preview))
        .route("/api/clean/run", post(clean_run))
        .route("/api/domains", get(list_domains).post(add_domain))
        .route(
            "/api/domains/{domain}",
            axum::routing::delete(delete_domain).put(update_domain),
        )
        .route(
            "/api/domains/{domain}/auth",
            axum::routing::put(put_domain_auth),
        )
        .route("/api/templates", get(list_templates))
        .route("/api/stacks/convert-run", post(convert_docker_run))
        .route("/api/stacks/security-check", post(check_stack_security))
        .route("/api/stacks/quick", post(quick_deploy))
        .route("/api/chat", post(chat))
        .route("/api/chat/stream", post(chat_stream))
        .route(
            "/api/chat/history",
            get(chat_history).delete(clear_chat_history),
        )
        .route("/api/chat/execute", post(chat_execute))
        .route("/api/kb", get(get_kb))
        .route("/api/kb/learned", post(add_kb_learned))
        .route(
            "/api/kb/learned/{id}",
            axum::routing::put(update_kb_learned).delete(delete_kb_learned),
        )
        .route("/api/tokens", get(list_api_tokens).post(create_api_token))
        .route("/api/tokens/{id}", axum::routing::delete(delete_api_token))
        .route("/api/stacks", get(list_stacks).post(deploy_stack))
        .route(
            "/api/stacks/{name}/source",
            post(deploy_source_http).layer(axum::extract::DefaultBodyLimit::max(48 * 1024 * 1024)),
        )
        .route("/api/stacks/{name}", axum::routing::delete(delete_stack))
        .route(
            "/api/stacks/{name}/config",
            axum::routing::put(put_stack_config),
        )
        .route("/api/stacks/{name}/update", post(update_stack_images))
        .route("/api/stacks/{name}/rollback", post(rollback_stack))
        .route("/api/stacks/{name}/backups", post(create_stack_backup))
        .route("/api/backups", get(list_backups))
        .route(
            "/api/backups/upload",
            post(upload_backup).layer(axum::extract::DefaultBodyLimit::disable()),
        )
        .route(
            "/api/backups/{stack}/{filename}",
            get(download_backup).delete(delete_backup),
        )
        .route(
            "/api/backups/{stack}/{filename}/restore",
            post(restore_backup),
        )
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/login", post(login))
        .route("/api/auth/onboarding", post(complete_onboarding))
        .route("/api/auth/status", get(auth_status))
        .route(
            "/api/mcp",
            post(mcp_http)
                .get(mcp_method_not_allowed)
                .delete(mcp_delete_session)
                .layer(axum::extract::DefaultBodyLimit::max(48 * 1024 * 1024)),
        )
        .route(
            "/api/mcp/{token}",
            post(mcp_http_with_token)
                .get(mcp_method_not_allowed)
                .delete(mcp_delete_session)
                .layer(axum::extract::DefaultBodyLimit::max(48 * 1024 * 1024)),
        )
        .merge(protected)
        .fallback(ui::serve_asset)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            stealth_gate_layer,
        ))
        .layer(middleware::from_fn_with_state(state.clone(), guard_layer))
        .with_state(state)
}

fn empty_404() -> Response {
    (
        StatusCode::NOT_FOUND,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        "",
    )
        .into_response()
}

fn is_direct_local_request(peer: Option<SocketAddr>, headers: &HeaderMap) -> bool {
    let Some(peer) = peer else { return false };
    if !peer.ip().is_loopback() {
        return false;
    }
    if headers.get("x-forwarded-proto").is_some()
        || headers.get("x-real-client-ip").is_some()
        || headers.get("x-forwarded-for").is_some()
    {
        return false;
    }
    match headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        Some(h) => matches!(
            guard::host_without_port(h).as_str(),
            "127.0.0.1" | "localhost" | "::1"
        ),
        None => true,
    }
}

fn query_param<'a>(query: Option<&'a str>, key: &str) -> Option<&'a str> {
    query?
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
        .filter(|v| !v.is_empty())
}

fn verify_onboarding_token(db: &Db, tok: &str) -> Option<i64> {
    if !auth::is_valid_setup_token_shape(tok) {
        return None;
    }
    let pending = db
        .get_setting(caddy::ONBOARDING_DONE_KEY)
        .ok()
        .flatten()
        .is_some_and(|v| v.trim() == "0");
    if !pending {
        return None;
    }
    let stored_hash = db
        .get_setting(caddy::ONBOARDING_HASH_KEY)
        .ok()
        .flatten()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())?;
    let exp = db
        .get_setting(caddy::ONBOARDING_EXPIRES_KEY)
        .ok()
        .flatten()
        .and_then(|s| s.trim().parse::<i64>().ok())?;
    if now_unix() > exp {
        return None;
    }
    let actual_hash = sha256_hex(tok.as_bytes());
    auth::ct_eq_str(&actual_hash, &stored_hash).then_some(exp)
}

async fn stealth_gate_layer(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    if path == "/api/mcp" || path.starts_with("/api/mcp/") {
        return next.run(req).await;
    }
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    if is_direct_local_request(peer, req.headers()) {
        return next.run(req).await;
    }
    let Ok(Some((slug, secret))) = caddy::get_entrance(&st.db) else {
        return next.run(req).await;
    };
    if caddy::is_onboarding_expired(&st.db, now_unix()) {
        return empty_404();
    }

    let expected_gate = auth::gate_cookie_value(&slug, &secret);
    let trimmed = path.trim_matches('/');
    if req.method() == axum::http::Method::GET && trimmed == slug {
        let headers = req.headers();
        let secure = peer.is_some_and(|p| is_https_request(p, headers, st.secure_cookie));
        let setup_tok = query_param(req.uri().query(), "setup");
        let mut resp = Response::new(axum::body::Body::empty());
        *resp.status_mut() = StatusCode::SEE_OTHER;
        {
            let h = resp.headers_mut();
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            h.insert(
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            );
        }
        if let Some(tok) = setup_tok {
            let client_ip = peer
                .map(|p| real_client_ip(p, headers))
                .unwrap_or_else(|| std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
            if st.limiter.check(client_ip).is_err() {
                return empty_404();
            }
            let Some(exp) = verify_onboarding_token(&st.db, tok) else {
                st.limiter.record_failure(client_ip);
                return empty_404();
            };
            st.limiter.record_success(client_ip);
            let remaining = (exp - now_unix()).clamp(60, 3600);
            let h = resp.headers_mut();
            h.insert(header::LOCATION, HeaderValue::from_static("/?onboarding=1"));
            if let Ok(v) = HeaderValue::from_str(&auth::gate_cookie(&expected_gate, secure)) {
                h.append(header::SET_COOKIE, v);
            }
            if let Ok(v) = HeaderValue::from_str(&auth::setup_cookie(tok, remaining, secure)) {
                h.append(header::SET_COOKIE, v);
            }
            return resp;
        }

        let h = resp.headers_mut();
        h.insert(header::LOCATION, HeaderValue::from_static("/"));
        if let Ok(v) = HeaderValue::from_str(&auth::gate_cookie(&expected_gate, secure)) {
            h.append(header::SET_COOKIE, v);
        }
        return resp;
    }

    let provided_gate = auth::cookie_value(req.headers(), auth::GATE_COOKIE);
    if provided_gate
        .as_deref()
        .is_some_and(|g| auth::ct_eq_str(g, &expected_gate))
    {
        next.run(req).await
    } else {
        empty_404()
    }
}

async fn guard_layer(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    let path = req.uri().path();
    let mcp_bearer = path == "/api/mcp"
        && origin.is_none()
        && auth::bearer_token(headers).is_some_and(|t| auth::is_valid_tp_token_shape(&t));
    let mcp_path_token = path
        .strip_prefix("/api/mcp/")
        .is_some_and(|t| !t.contains('/') && auth::is_valid_tp_token_shape(t))
        && origin.is_none();
    if !mcp_bearer && !mcp_path_token && !st.is_host_allowed(host, origin) {
        return ApiError::new(StatusCode::FORBIDDEN, "Host/Origin không được phép").into_response();
    }
    next.run(req).await
}

/// Resolves client IP while preventing header spoofing from non-loopback peers.
/// Forwarded IP headers are honored only when connected via the local Caddy proxy (`127.0.0.1` / `::1`).
fn real_client_ip(peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    if !peer.ip().is_loopback() {
        return peer.ip();
    }
    if let Some(val) = headers
        .get("x-real-client-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<IpAddr>().ok())
    {
        return val;
    }
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        if let Some(ip) = xff
            .split(',')
            .next_back()
            .and_then(|s| s.trim().parse::<IpAddr>().ok())
        {
            return ip;
        }
    }
    peer.ip()
}

fn is_https_request(peer: SocketAddr, headers: &HeaderMap, base_secure: bool) -> bool {
    if base_secure {
        return true;
    }
    if !peer.ip().is_loopback() {
        return false;
    }
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"))
}

fn unauthorized() -> Response {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "Chưa đăng nhập hoặc phiên đã hết hạn",
    )
    .into_response()
}

async fn require_auth(State(st): State<AppState>, mut req: Request, next: Next) -> Response {
    let Some(token) = auth::cookie_value(req.headers(), SESSION_COOKIE) else {
        return unauthorized();
    };
    let hash = sha256_hex(token.as_bytes());
    match st.db.session_valid(&hash, now_unix()) {
        Ok(true) => {
            req.extensions_mut().insert(SessionId(hash));
            next.run(req).await
        }
        Ok(false) => unauthorized(),
        Err(e) => ApiError::from(e).into_response(),
    }
}

fn current_actor(st: &AppState) -> String {
    st.db
        .get_admin()
        .ok()
        .flatten()
        .map(|a| a.username)
        .unwrap_or_else(|| auth::DEFAULT_ADMIN.to_string())
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "version": tiny_core::VERSION }))
}

// ---- auth ----

#[derive(Debug, Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

async fn login(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let ip = real_client_ip(peer, &headers);
    let secure_cookie = is_https_request(peer, &headers, st.secure_cookie);
    if let Err(wait) = st.limiter.check(ip) {
        let mins = wait.as_secs().div_ceil(60).max(1);
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Đăng nhập sai quá nhiều lần. Thử lại sau {mins} phút"),
        ));
    }
    if body.username.len() > 64 || body.password.len() > 4 * auth::MAX_PASSWORD_LEN {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Dữ liệu không hợp lệ",
        ));
    }

    let ok = match st.db.get_admin()? {
        Some(admin) => {
            let user_ok = admin.username == body.username;
            let (pw, hash) = (body.password, admin.password_hash);
            // Always verify, even for a wrong username, to keep timing uniform.
            let pw_ok = tokio::task::spawn_blocking(move || auth::verify_password(&pw, &hash))
                .await
                .unwrap_or(false);
            user_ok && pw_ok
        }
        None => false,
    };

    let ip_s = ip.to_string();
    if !ok {
        st.limiter.record_failure(ip);
        st.db.audit_best_effort(
            "anonymous",
            "login_failed",
            Some(&body.username),
            Some(&ip_s),
        );
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "Sai tên đăng nhập hoặc mật khẩu",
        ));
    }

    st.limiter.record_success(ip);
    let (token, token_hash) = auth::new_session_token()?;
    let user_agent: Option<String> = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(200).collect());
    st.db.create_session(
        &token_hash,
        now_unix() + SESSION_TTL_SECS,
        Some(&ip_s),
        user_agent.as_deref(),
    )?;
    st.db
        .audit_best_effort(&body.username, "login", None, Some(&ip_s));
    Ok((
        [(
            header::SET_COOKIE,
            auth::session_cookie(&token, secure_cookie),
        )],
        Json(json!({ "ok": true })),
    )
        .into_response())
}

async fn auth_status(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let authenticated = match auth::cookie_value(&headers, SESSION_COOKIE) {
        Some(t) => st.db.session_valid(&sha256_hex(t.as_bytes()), now_unix())?,
        None => false,
    };
    let onboarding = auth::cookie_value(&headers, auth::SETUP_COOKIE)
        .is_some_and(|t| verify_onboarding_token(&st.db, &t).is_some());
    let entrance_url = if authenticated || onboarding {
        match (
            caddy::get_panel_domain(&st.db)?,
            caddy::get_entrance_slug(&st.db)?,
        ) {
            (Some(pd), Some(slug)) => Some(format!("https://{pd}/{slug}")),
            _ => None,
        }
    } else {
        None
    };
    Ok(Json(json!({
        "authenticated": authenticated,
        "onboarding": onboarding,
        "entrance_url": entrance_url,
    })))
}

#[derive(Debug, Deserialize)]
struct OnboardingRequest {
    #[serde(default)]
    username: Option<String>,
    new_password: String,
}

async fn complete_onboarding(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<OnboardingRequest>,
) -> Result<Response, ApiError> {
    let ip = real_client_ip(peer, &headers);
    if let Err(wait) = st.limiter.check(ip) {
        let mins = wait.as_secs().div_ceil(60).max(1);
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Thử quá nhiều lần. Thử lại sau {mins} phút"),
        ));
    }

    let setup_ok = auth::cookie_value(&headers, auth::SETUP_COOKIE)
        .is_some_and(|t| verify_onboarding_token(&st.db, &t).is_some());
    if !setup_ok {
        st.limiter.record_failure(ip);
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "Link kích hoạt không hợp lệ hoặc đã hết hạn",
        ));
    }

    auth::validate_new_password(&body.new_password)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?;

    let current_user = st
        .db
        .get_admin()?
        .map(|a| a.username)
        .unwrap_or_else(|| auth::DEFAULT_ADMIN.to_string());
    let username = body
        .username
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(current_user);
    if username.len() > 64
        || !username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Tên đăng nhập chỉ gồm chữ, số, '_', '-', '.' (tối đa 64 ký tự)",
        ));
    }

    let new_password = body.new_password;
    let new_hash = tokio::task::spawn_blocking(move || auth::hash_password(&new_password))
        .await
        .map_err(|e| anyhow!("hash task: {e}"))??;
    st.db.set_admin(&username, &new_hash)?;
    st.db.delete_all_sessions()?;
    commands::remove_initial_password(&st.data_dir);
    caddy::mark_onboarding_done(&st.db)?;

    st.limiter.record_success(ip);
    let ip_s = ip.to_string();
    let (session_tok, session_hash) = auth::new_session_token()?;
    let user_agent: Option<String> = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(200).collect());
    st.db.create_session(
        &session_hash,
        now_unix() + SESSION_TTL_SECS,
        Some(&ip_s),
        user_agent.as_deref(),
    )?;
    st.db
        .audit_best_effort(&username, "onboarding_completed", None, Some(&ip_s));

    let secure_cookie = is_https_request(peer, &headers, st.secure_cookie);
    let mut resp = Json(json!({ "ok": true })).into_response();
    let h = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&auth::session_cookie(&session_tok, secure_cookie)) {
        h.append(header::SET_COOKIE, v);
    }
    if let Ok(v) = HeaderValue::from_str(&auth::clear_setup_cookie(secure_cookie)) {
        h.append(header::SET_COOKIE, v);
    }
    Ok(resp)
}

async fn logout(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Extension(SessionId(hash)): Extension<SessionId>,
) -> Result<Response, ApiError> {
    let secure_cookie = is_https_request(peer, &headers, st.secure_cookie);
    st.db.delete_session(&hash)?;
    st.db
        .audit_best_effort(&current_actor(&st), "logout", None, None);
    Ok((
        [(
            header::SET_COOKIE,
            auth::clear_session_cookie(secure_cookie),
        )],
        Json(json!({ "ok": true })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct ChangePasswordRequest {
    current_password: String,
    new_password: String,
}

async fn change_password(
    State(st): State<AppState>,
    Json(body): Json<ChangePasswordRequest>,
) -> Result<Response, ApiError> {
    auth::validate_new_password(&body.new_password)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    let admin = st
        .db
        .get_admin()?
        .ok_or_else(|| anyhow!("admin account missing"))?;

    let (current, hash) = (body.current_password, admin.password_hash.clone());
    let ok = tokio::task::spawn_blocking(move || auth::verify_password(&current, &hash))
        .await
        .unwrap_or(false);
    if !ok {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "Mật khẩu hiện tại không đúng",
        ));
    }

    let new_password = body.new_password;
    let new_hash = tokio::task::spawn_blocking(move || auth::hash_password(&new_password))
        .await
        .map_err(|e| anyhow!("hash task: {e}"))??;
    st.db.set_admin(&admin.username, &new_hash)?;
    st.db.delete_all_sessions()?;
    commands::remove_initial_password(&st.data_dir);
    let _ = caddy::mark_onboarding_done(&st.db);
    st.db
        .audit_best_effort(&admin.username, "password_changed", None, None);
    Ok((
        [(
            header::SET_COOKIE,
            auth::clear_session_cookie(st.secure_cookie),
        )],
        Json(json!({ "ok": true, "relogin": true })),
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
struct AuditQuery {
    limit: Option<usize>,
}

async fn list_audit(
    State(st): State<AppState>,
    Query(q): Query<AuditQuery>,
) -> Result<Json<Vec<AuditEntry>>, ApiError> {
    Ok(Json(st.db.list_audit(q.limit.unwrap_or(100).min(500))?))
}

async fn verify_audit(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    Ok(Json(match st.db.verify_audit_chain()? {
        AuditCheck::Intact(n) => json!({ "intact": true, "entries": n }),
        AuditCheck::Broken(id) => json!({ "intact": false, "broken_at": id }),
    }))
}

// ---- host & metrics ----

async fn host_info(State(st): State<AppState>) -> Json<Value> {
    Json(json!({
        "hostname": System::host_name(),
        "os": System::long_os_version(),
        "kernel": System::kernel_version(),
        "cpu_count": st.metrics.latest().map(|s| s.cpu_count),
        "version": tiny_core::VERSION,
        "mode": st.current_mode(),
    }))
}

async fn metrics_live(State(st): State<AppState>) -> Result<Json<Snapshot>, ApiError> {
    st.metrics.latest().map(Json).ok_or_else(|| {
        ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "Chưa có số liệu, thử lại sau vài giây",
        )
    })
}

async fn metrics_history(State(st): State<AppState>) -> Json<Vec<HistoryPoint>> {
    Json(st.metrics.history())
}

async fn metrics_stream(
    State(st): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let init = (st.metrics.clone(), tokio::time::interval(LIVE_INTERVAL));
    let stream = futures_util::stream::unfold(init, |(store, mut tick)| async move {
        tick.tick().await;
        let event = match store.latest() {
            Some(snap) => Event::default()
                .event("metrics")
                .json_data(&snap)
                .unwrap_or_else(|_| Event::default().comment("serialize error")),
            None => Event::default().comment("waiting"),
        };
        Some((Ok::<Event, Infallible>(event), (store, tick)))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

// ---- containers ----

#[derive(Debug, Deserialize)]
struct ListQuery {
    memory: Option<bool>,
}

async fn list_containers(
    State(st): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<ContainerView>>, ApiError> {
    Ok(Json(st.docker.list(q.memory.unwrap_or(true)).await?))
}

async fn inspect_container(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ContainerDetail>, ApiError> {
    Ok(Json(st.docker.inspect(&id).await?))
}

#[derive(Debug, Deserialize)]
struct LogsQuery {
    tail: Option<usize>,
}

async fn container_logs(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<LogsQuery>,
) -> Result<Json<Vec<LogLine>>, ApiError> {
    Ok(Json(st.docker.tail_logs(&id, q.tail.unwrap_or(200)).await?))
}

async fn container_logs_ws(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<LogsQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let rx = st.docker.spawn_logs(&id, q.tail.unwrap_or(100), true)?;
    Ok(ws.on_upgrade(move |socket| pump_logs(socket, rx)))
}

async fn pump_logs(mut socket: WebSocket, mut rx: mpsc::Receiver<Result<LogLine, DockerError>>) {
    while let Some(item) = rx.recv().await {
        let payload = match item {
            Ok(line) => serde_json::to_string(&line),
            Err(e) => serde_json::to_string(&json!({ "error": e.to_string() })),
        };
        let Ok(text) = payload else { continue };
        if socket.send(Message::Text(text.into())).await.is_err() {
            return;
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}

async fn container_action(
    State(st): State<AppState>,
    Path((id, action)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let parsed: Action = action
        .parse()
        .map_err(|e: String| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    st.docker.action(&id, parsed).await?;
    st.db.audit_best_effort(
        &current_actor(&st),
        &format!("container_{action}"),
        Some(&id),
        None,
    );
    Ok(Json(json!({ "ok": true })))
}

// ---- AI doctor & settings (F6) ----

async fn get_ai_settings(State(st): State<AppState>) -> Result<Json<AiConfigView>, ApiError> {
    let cfg = ai::load_config(&st.db)?;
    Ok(Json(ai::config_view(cfg.as_ref())))
}

async fn put_ai_settings(
    State(st): State<AppState>,
    Json(body): Json<AiConfigUpdate>,
) -> Result<Json<AiConfigView>, ApiError> {
    let view = ai::save_config(&st.db, body)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "ai_settings_updated",
        Some(view.provider.as_str()),
        Some(&view.model),
    );
    Ok(Json(view))
}

async fn test_ai_settings(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let cfg = ai::load_config(&st.db)?
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Chưa cấu hình AI"))?;
    let reply = ai::test_connection(&cfg)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(json!({ "ok": true, "reply": reply })))
}

async fn diagnose_preview(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let ctx = st.docker.diagnostic_context(&id).await?;
    let formatted = ai::format_context(&ctx);
    let cfg = ai::load_config(&st.db)?;
    let consent_given = cfg.as_ref().is_some_and(|c| c.consent_given);
    Ok(Json(json!({
        "context": ctx,
        "formatted": formatted,
        "consent_given": consent_given,
    })))
}

#[derive(Debug, Default, Deserialize)]
struct LangQuery {
    #[serde(default)]
    lang: Option<String>,
}

async fn diagnose_run(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<LangQuery>,
) -> Result<Json<DiagnosisRecord>, ApiError> {
    let lang = assistant::norm_lang(q.lang.as_deref());
    let ctx = st.docker.diagnostic_context(&id).await?;
    st.learner.record_incident_from_ctx(&ctx);

    let query = format!(
        "{} {} {}",
        ctx.image,
        ctx.exit_code.unwrap_or_default(),
        ctx.log.tail.join(" ")
    );
    let learned_hits: Vec<tiny_core::kb::LearnedHit> = st
        .db
        .search_kb_learned(&query, Some(&ctx.image), 2)
        .unwrap_or_default()
        .into_iter()
        .map(|r| tiny_core::kb::LearnedHit {
            title: r.title,
            symptom: r.symptom,
            solution: r.solution,
            verified_count: r.verified_count,
        })
        .collect();

    let usable_ai = ai::load_config(&st.db)?.filter(|c| {
        !c.provider.needs_key() || c.api_key.as_deref().is_some_and(|k| !k.trim().is_empty())
    });

    let (provider_name, model_name, reply) = if let Some(cfg) = usable_ai {
        let rag = tiny_core::kb::micro_rag_block(&query, Some(&ctx.image), &learned_hits, lang);
        let reply = ai::diagnose_with_rag(&cfg, &ctx, &rag, lang)
            .await
            .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e.to_string()))?;
        let _ = ai::mark_consent(&st.db);
        (cfg.provider.as_str().to_string(), cfg.model, reply)
    } else {
        let reply = tiny_core::kb::format_local_diagnosis(&ctx, lang, &learned_hits);
        ("local-kb".to_string(), "offline-v1".to_string(), reply)
    };

    let rec_id = st.db.save_diagnosis(
        &id,
        &ctx.container,
        &provider_name,
        &model_name,
        ctx.exit_code,
        ctx.oom_killed,
        &reply,
    )?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "container_diagnose",
        Some(&ctx.container),
        Some(&provider_name),
    );
    Ok(Json(DiagnosisRecord {
        id: rec_id,
        ts: now_unix(),
        container_id: id,
        container_name: ctx.container,
        provider: provider_name,
        model: model_name,
        exit_code: ctx.exit_code,
        oom_killed: ctx.oom_killed,
        diagnosis: reply,
    }))
}

async fn diagnose_history(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<DiagnosisRecord>>, ApiError> {
    Ok(Json(st.db.list_diagnoses(&id, 10)?))
}

// ---- alerts & watchers (F7) ----

async fn get_alerts_settings(
    State(st): State<AppState>,
) -> Result<Json<AlertsConfigView>, ApiError> {
    let cfg = alerts::load_config(&st.db)?;
    Ok(Json(alerts::config_view(&cfg)))
}

async fn put_alerts_settings(
    State(st): State<AppState>,
    Json(body): Json<AlertsConfigUpdate>,
) -> Result<Json<AlertsConfigView>, ApiError> {
    let view = alerts::save_config(&st.db, body)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "alerts_settings_updated",
        Some(if view.telegram_enabled {
            "telegram"
        } else {
            "off"
        }),
        None,
    );
    Ok(Json(view))
}

async fn test_alerts_settings(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    alerts::send_test(&st.db)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

async fn list_alerts(State(st): State<AppState>) -> Result<Json<Vec<AlertRecord>>, ApiError> {
    Ok(Json(st.db.list_alerts(50)?))
}

// ---- disk clean (F8) ----

async fn clean_preview(State(st): State<AppState>) -> Result<Json<CleanPreview>, ApiError> {
    Ok(Json(st.docker.clean_preview().await?))
}

async fn clean_run(
    State(st): State<AppState>,
    body: Option<Json<CleanOptions>>,
) -> Result<Json<CleanResult>, ApiError> {
    let opts = body.map(|b| b.0).unwrap_or_default();
    let res = st.docker.clean_run(opts).await?;
    let reclaimed = tiny_core::format::human_bytes(res.reclaimed_bytes);
    st.learner.spawn_verify_resolution(
        st.db.clone(),
        st.docker.clone(),
        "*",
        format!("Dọn rác Docker giải phóng {reclaimed} dung lượng ổ đĩa"),
    );
    st.db.audit_best_effort(
        &current_actor(&st),
        "disk_clean",
        Some("docker"),
        Some(&reclaimed),
    );
    Ok(Json(res))
}

// ---- domains & SSL (F9) ----

async fn list_domains(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let domains: Vec<DomainRecord> = st.db.list_domains()?;
    let caddy_running = caddy::is_running(caddy::DEFAULT_ADMIN_URL).await;
    Ok(Json(json!({
        "mode": st.current_mode(),
        "caddy_running": caddy_running,
        "domains": domains,
        "health": crate::sitewatch::load_health(&st.db),
    })))
}

#[derive(Debug, Deserialize)]
struct AddDomainRequest {
    domain: String,
    container: String,
    port: u16,
    #[serde(default)]
    force: bool,
    #[serde(default)]
    basic_auth_user: Option<String>,
    #[serde(default)]
    basic_auth_password: Option<String>,
}

async fn add_domain(
    State(st): State<AppState>,
    Json(body): Json<AddDomainRequest>,
) -> Result<Json<DomainRecord>, ApiError> {
    if st.current_mode() != "standalone" {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Chức năng Domain/SSL chỉ khả dụng ở chế độ Standalone",
        ));
    }
    let auth_pair = match (
        body.basic_auth_user
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        body.basic_auth_password
            .as_deref()
            .filter(|s| !s.is_empty()),
    ) {
        (Some(u), Some(p)) => {
            let user = caddy::validate_basic_user(u)
                .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
            let pw = p.to_string();
            let hash = tokio::task::spawn_blocking(move || caddy::hash_basic_password(&pw))
                .await
                .map_err(|e| anyhow!("bcrypt task: {e}"))?
                .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
            Some((user, hash))
        }
        (None, None) => None,
        _ => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Cần nhập đủ tên đăng nhập và mật khẩu để bật khoá domain",
            ));
        }
    };

    let mut rec = caddy::add_domain(
        caddy::DEFAULT_ADMIN_URL,
        &st.db,
        &st.docker,
        &body.domain,
        &body.container,
        body.port,
        body.force,
    )
    .await
    .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;

    if let Some((user, hash)) = auth_pair {
        if let Err(e) = caddy::update_domain_auth(
            caddy::DEFAULT_ADMIN_URL,
            &st.db,
            &st.docker,
            &rec.domain,
            Some((user.clone(), hash)),
        )
        .await
        {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, e.to_string()));
        }
        rec.basic_auth_user = Some(user);
    }

    st.db.audit_best_effort(
        &current_actor(&st),
        "domain_added",
        Some(&rec.domain),
        Some(&format!("{}:{}", rec.container_name, rec.container_port)),
    );
    Ok(Json(rec))
}

#[derive(Debug, Deserialize)]
struct DomainAuthRequest {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

async fn put_domain_auth(
    State(st): State<AppState>,
    Path(domain): Path<String>,
    Json(body): Json<DomainAuthRequest>,
) -> Result<Json<Value>, ApiError> {
    if st.current_mode() != "standalone" {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Chức năng Domain/SSL chỉ khả dụng ở chế độ Standalone",
        ));
    }
    let auth = if body.enabled {
        let u = body.username.as_deref().unwrap_or("");
        let p = body.password.as_deref().unwrap_or("");
        let user = caddy::validate_basic_user(u)
            .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
        let pw = p.to_string();
        let hash = tokio::task::spawn_blocking(move || caddy::hash_basic_password(&pw))
            .await
            .map_err(|e| anyhow!("bcrypt task: {e}"))?
            .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
        Some((user, hash))
    } else {
        None
    };

    caddy::update_domain_auth(caddy::DEFAULT_ADMIN_URL, &st.db, &st.docker, &domain, auth)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;

    st.db.audit_best_effort(
        &current_actor(&st),
        if body.enabled {
            "domain_auth_enabled"
        } else {
            "domain_auth_disabled"
        },
        Some(&domain),
        None,
    );
    Ok(Json(json!({ "ok": true })))
}

async fn delete_domain(
    State(st): State<AppState>,
    Path(domain): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if st.current_mode() != "standalone" {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Chức năng Domain/SSL chỉ khả dụng ở chế độ Standalone",
        ));
    }
    let deleted = caddy::remove_domain(caddy::DEFAULT_ADMIN_URL, &st.db, &st.docker, &domain)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    if deleted {
        st.db
            .audit_best_effort(&current_actor(&st), "domain_removed", Some(&domain), None);
    }
    Ok(Json(json!({ "ok": deleted })))
}

#[derive(Debug, Deserialize)]
struct UpdateDomainRequest {
    /// New domain name; omitted or empty keeps the current one.
    #[serde(default)]
    domain: Option<String>,
    container: String,
    port: u16,
    #[serde(default)]
    force: bool,
}

async fn update_domain(
    State(st): State<AppState>,
    Path(domain): Path<String>,
    Json(body): Json<UpdateDomainRequest>,
) -> Result<Json<DomainRecord>, ApiError> {
    if st.current_mode() != "standalone" {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Chức năng Domain/SSL chỉ khả dụng ở chế độ Standalone",
        ));
    }
    let new_name = body
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&domain);
    let rec = caddy::update_domain(
        caddy::DEFAULT_ADMIN_URL,
        &st.db,
        &st.docker,
        &domain,
        new_name,
        &body.container,
        body.port,
        body.force,
    )
    .await
    .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "domain_updated",
        Some(&rec.domain),
        Some(&format!(
            "{domain} -> {}:{}",
            rec.container_name, rec.container_port
        )),
    );
    Ok(Json(rec))
}

#[derive(Debug, Deserialize)]
struct ModeUpdateRequest {
    mode: String,
}

async fn put_mode_setting(
    State(st): State<AppState>,
    Json(body): Json<ModeUpdateRequest>,
) -> Result<Json<Value>, ApiError> {
    let next = body.mode.trim().to_ascii_lowercase();
    if next != "standalone" && next != "sidecar" {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Chế độ chỉ nhận 'standalone' hoặc 'sidecar'",
        ));
    }
    st.db.set_setting(commands::MODE_SETTING_KEY, &next)?;
    *st.mode.write().unwrap_or_else(|p| p.into_inner()) = next.clone();
    let caddy_running = caddy::is_running(caddy::DEFAULT_ADMIN_URL).await;
    if next == "standalone" && caddy_running {
        if let Err(e) = caddy::sync(caddy::DEFAULT_ADMIN_URL, &st.db, &st.docker).await {
            tracing::warn!(error = %e, "chưa đồng bộ được Caddy sau khi bật standalone");
        }
    }
    st.db
        .audit_best_effort(&current_actor(&st), "mode_changed", Some(&next), None);
    Ok(Json(json!({
        "ok": true,
        "mode": next,
        "caddy_running": caddy_running,
    })))
}

fn panel_entrance_meta(
    db: &Db,
    panel_domain: Option<&str>,
) -> (Option<String>, Option<String>, bool) {
    let slug = caddy::get_entrance_slug(db).ok().flatten();
    let url = match (panel_domain, slug.as_deref()) {
        (Some(pd), Some(s)) => Some(format!("https://{pd}/{s}")),
        _ => None,
    };
    let onboarding_pending = db
        .get_setting(caddy::ONBOARDING_DONE_KEY)
        .ok()
        .flatten()
        .is_some_and(|v| v.trim() == "0");
    (slug, url, onboarding_pending)
}

async fn get_panel_domain(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let panel_domain = caddy::get_panel_domain(&st.db)?;
    let caddy_running = caddy::is_running(caddy::DEFAULT_ADMIN_URL).await;
    let public_ip = caddy::vps_public_ipv4().await.map(|ip| ip.to_string());
    let (entrance_slug, entrance_url, onboarding_pending) =
        panel_entrance_meta(&st.db, panel_domain.as_deref());
    Ok(Json(json!({
        "panel_domain": panel_domain,
        "caddy_running": caddy_running,
        "mode": st.current_mode(),
        "public_ip": public_ip,
        "entrance_slug": entrance_slug,
        "entrance_url": entrance_url,
        "onboarding_pending": onboarding_pending,
    })))
}

#[derive(Debug, Deserialize)]
struct SetPanelDomainRequest {
    #[serde(default)]
    auto: bool,
    #[serde(default)]
    domain: Option<String>,
    #[serde(default)]
    force: bool,
}

async fn set_panel_domain(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<SetPanelDomainRequest>,
) -> Result<Response, ApiError> {
    let caddy_running = caddy::is_running(caddy::DEFAULT_ADMIN_URL).await;
    if st.current_mode() != "standalone" {
        if caddy_running {
            st.db
                .set_setting(commands::MODE_SETTING_KEY, "standalone")?;
            *st.mode.write().unwrap_or_else(|p| p.into_inner()) = "standalone".to_string();
        } else {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Cần chế độ Standalone và Caddy đang chạy (127.0.0.1:2019) để bật Auto-HTTPS",
            ));
        }
    }

    let port = match st.base_bind.port() {
        0 => 7878,
        p => p,
    };
    let upstream = format!("127.0.0.1:{port}");
    let panel_domain = if body.auto {
        caddy::enable_auto_panel_domain(
            caddy::DEFAULT_ADMIN_URL,
            &st.db,
            &st.docker,
            Some(&upstream),
        )
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?
    } else {
        let raw = body.domain.as_deref().unwrap_or("").trim();
        if raw.is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Hãy nhập tên miền hoặc bật Auto-HTTPS (sslip.io)",
            ));
        }
        caddy::set_panel_domain(
            caddy::DEFAULT_ADMIN_URL,
            &st.db,
            &st.docker,
            Some(raw),
            Some(&upstream),
            body.force,
        )
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?
        .unwrap_or_default()
    };

    st.rebuild_allowed_hosts();
    let (slug, secret) = caddy::ensure_entrance(&st.db)?;
    let (entrance_slug, entrance_url, onboarding_pending) =
        panel_entrance_meta(&st.db, Some(&panel_domain));
    st.db.audit_best_effort(
        &current_actor(&st),
        "panel_domain_set",
        Some(&panel_domain),
        None,
    );

    let secure_cookie = is_https_request(peer, &headers, st.secure_cookie);
    let gate_val = auth::gate_cookie_value(&slug, &secret);
    let mut resp = Json(json!({
        "ok": true,
        "panel_domain": panel_domain,
        "mode": st.current_mode(),
        "entrance_slug": entrance_slug,
        "entrance_url": entrance_url,
        "onboarding_pending": onboarding_pending,
    }))
    .into_response();
    if let Ok(v) = HeaderValue::from_str(&auth::gate_cookie(&gate_val, secure_cookie)) {
        resp.headers_mut().append(header::SET_COOKIE, v);
    }
    Ok(resp)
}

async fn rotate_entrance(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (slug, secret) = caddy::rotate_entrance(&st.db)?;
    let pd = caddy::get_panel_domain(&st.db)?;
    let entrance_url = pd.as_deref().map(|d| format!("https://{d}/{slug}"));
    st.db
        .audit_best_effort(&current_actor(&st), "entrance_rotated", Some(&slug), None);

    let secure_cookie = is_https_request(peer, &headers, st.secure_cookie);
    let gate_val = auth::gate_cookie_value(&slug, &secret);
    let mut resp = Json(json!({
        "ok": true,
        "entrance_slug": slug,
        "entrance_url": entrance_url,
    }))
    .into_response();
    if let Ok(v) = HeaderValue::from_str(&auth::gate_cookie(&gate_val, secure_cookie)) {
        resp.headers_mut().append(header::SET_COOKIE, v);
    }
    Ok(resp)
}

async fn delete_panel_domain(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    caddy::set_panel_domain(
        caddy::DEFAULT_ADMIN_URL,
        &st.db,
        &st.docker,
        None,
        None,
        false,
    )
    .await
    .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.rebuild_allowed_hosts();
    st.db
        .audit_best_effort(&current_actor(&st), "panel_domain_removed", None, None);
    Ok(Json(json!({
        "ok": true,
        "panel_domain": null,
    })))
}

// ---- stacks & templates ----

async fn list_templates() -> Json<Vec<AppTemplate>> {
    Json(stacks::templates())
}

#[derive(Debug, Deserialize)]
struct ConvertRunRequest {
    command: String,
}

async fn convert_docker_run(Json(body): Json<ConvertRunRequest>) -> Result<Json<Value>, ApiError> {
    let out = tiny_core::compose::docker_run_to_compose(&body.command)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(json!({
        "name": out.service_name,
        "compose_yml": out.compose_yml,
    })))
}

#[derive(Debug, Deserialize)]
struct SecurityCheckRequest {
    compose_yml: String,
}

async fn check_stack_security(Json(body): Json<SecurityCheckRequest>) -> Json<Value> {
    let report = tiny_core::compose::inspect_compose_security(&body.compose_yml);
    let hardened_yml = tiny_core::compose::harden_compose(&body.compose_yml);
    let with_volume_yml = tiny_core::compose::attach_default_volume(&body.compose_yml);
    Json(json!({
        "blockers": report.blockers,
        "warnings": report.warnings,
        "stateless": report.stateless,
        "hardened_yml": hardened_yml,
        "with_volume_yml": with_volume_yml,
    }))
}

#[derive(Debug, Deserialize)]
struct UpdateStackConfigRequest {
    env_items: Vec<stacks::StackEnvItem>,
    #[serde(default)]
    mem_limit: Option<String>,
}

async fn put_stack_config(
    State(st): State<AppState>,
    Path(name): Path<String>,
    Json(body): Json<UpdateStackConfigRequest>,
) -> Result<Json<Value>, ApiError> {
    let mem_note = body
        .mem_limit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|m| format!("đặt mem_limit={m}"))
        .unwrap_or_default();
    let keys_note: Vec<String> = body
        .env_items
        .iter()
        .map(|i| i.key.trim().to_string())
        .filter(|k| !k.is_empty())
        .take(6)
        .collect();
    let mut parts = Vec::new();
    if !mem_note.is_empty() {
        parts.push(mem_note);
    }
    if !keys_note.is_empty() {
        parts.push(format!("cập nhật biến .env ({})", keys_note.join(", ")));
    }
    let fix_desc = if parts.is_empty() {
        "Cập nhật cấu hình stack".to_string()
    } else {
        format!("Cấu hình stack: {}", parts.join(", "))
    };

    let output = stacks::update_stack_config(&st.data_dir, &name, body.env_items, body.mem_limit)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.learner
        .spawn_verify_resolution(st.db.clone(), st.docker.clone(), name.clone(), fix_desc);
    st.db.audit_best_effort(
        &current_actor(&st),
        "stack_config_updated",
        Some(&name),
        None,
    );
    Ok(Json(json!({ "ok": true, "output": output })))
}

async fn update_stack_images(
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<stacks::StackUpdateResult>, ApiError> {
    let res = stacks::safe_update_stack(&st.data_dir, &st.docker, &name)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    if res.healthy {
        st.learner.spawn_verify_resolution(
            st.db.clone(),
            st.docker.clone(),
            name.clone(),
            "Cập nhật image Docker mới nhất cho stack",
        );
    }
    let action = if res.rolled_back {
        "stack_update_rolled_back"
    } else {
        "stack_updated"
    };
    st.db.audit_best_effort(
        &current_actor(&st),
        action,
        Some(&name),
        res.backup.as_deref(),
    );
    Ok(Json(res))
}

async fn rollback_stack(
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let output = stacks::rollback_stack(&st.data_dir, &name)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.learner.spawn_verify_resolution(
        st.db.clone(),
        st.docker.clone(),
        name.clone(),
        "Hoàn tác (Rollback) stack về bản image/cấu hình ổn định trước đó",
    );
    st.db
        .audit_best_effort(&current_actor(&st), "stack_rollback", Some(&name), None);
    Ok(Json(json!({ "ok": true, "output": output })))
}

// ---- backups ----

async fn list_backups(State(st): State<AppState>) -> Result<Json<Vec<BackupRecord>>, ApiError> {
    Ok(Json(backup::list_backups(&st.data_dir)?))
}

async fn create_stack_backup(
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<BackupRecord>, ApiError> {
    let rec = backup::create_backup(&st.data_dir, &st.docker, &name)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "backup_created",
        Some(&rec.stack),
        Some(&rec.filename),
    );
    Ok(Json(rec))
}

async fn download_backup(
    State(st): State<AppState>,
    Path((stack, filename)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let path = backup::backup_file_path(&st.data_dir, &stack, &filename)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    let meta = tokio::fs::metadata(&path).await.map_err(|_| {
        ApiError::new(
            StatusCode::NOT_FOUND,
            format!("Không tìm thấy file backup '{filename}'"),
        )
    })?;
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let stream = futures_util::stream::try_unfold(file, |mut f| async move {
        use tokio::io::AsyncReadExt;
        let mut buf = vec![0u8; 64 * 1024];
        let n = f.read(&mut buf).await?;
        if n == 0 {
            Ok::<_, std::io::Error>(None)
        } else {
            buf.truncate(n);
            Ok(Some((axum::body::Bytes::from(buf), f)))
        }
    });

    let disp = format!("attachment; filename=\"{filename}\"");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static("application/gzip"),
    );
    if let Ok(v) = header::HeaderValue::from_str(&disp) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = header::HeaderValue::from_str(&meta.len().to_string()) {
        headers.insert(header::CONTENT_LENGTH, v);
    }

    Ok((headers, axum::body::Body::from_stream(stream)).into_response())
}

async fn delete_backup(
    State(st): State<AppState>,
    Path((stack, filename)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let ok = backup::delete_backup(&st.data_dir, &stack, &filename)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    if ok {
        st.db.audit_best_effort(
            &current_actor(&st),
            "backup_deleted",
            Some(&stack),
            Some(&filename),
        );
    }
    Ok(Json(json!({ "ok": ok })))
}

async fn restore_backup(
    State(st): State<AppState>,
    Path((stack, filename)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    let output = backup::restore_backup(&st.data_dir, &st.docker, &stack, &filename)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "backup_restored",
        Some(&stack),
        Some(&filename),
    );
    Ok(Json(json!({ "ok": true, "output": output })))
}

#[derive(Debug, Deserialize)]
struct UploadBackupQuery {
    stack: String,
    #[serde(default)]
    restore: bool,
}

async fn upload_backup(
    State(st): State<AppState>,
    Query(q): Query<UploadBackupQuery>,
    body: axum::body::Body,
) -> Result<Json<Value>, ApiError> {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    let stack = stacks::validate_stack_name(&q.stack)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    let ts = now_unix();
    let filename = format!("{stack}-upload-{ts}.tar.gz");
    let dest = backup::backup_file_path(&st.data_dir, &stack, &filename)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    let tmp = dest.with_extension("part");

    let mut file = tokio::fs::File::create(&tmp)
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut stream = body.into_data_stream();
    let mut total: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let bytes = match chunk {
            Ok(b) => b,
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                return Err(ApiError::new(StatusCode::BAD_REQUEST, e.to_string()));
            }
        };
        total += bytes.len() as u64;
        if total > backup::MAX_BACKUP_UPLOAD_BYTES {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "File backup vượt quá 512 MiB",
            ));
        }
        if let Err(e) = file.write_all(&bytes).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                e.to_string(),
            ));
        }
    }
    if let Err(e) = file.flush().await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            e.to_string(),
        ));
    }
    drop(file);

    if total == 0 {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "File backup trống"));
    }

    if let Err(e) = backup::verify_archive_safe(&tmp).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(ApiError::new(StatusCode::BAD_REQUEST, e.to_string()));
    }
    tokio::fs::rename(&tmp, &dest)
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    crate::store::set_mode(&dest, 0o600).ok();

    let mut restore_output: Option<String> = None;
    if q.restore {
        let out = backup::restore_backup(&st.data_dir, &st.docker, &stack, &filename)
            .await
            .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
        restore_output = Some(out);
    }

    st.db.audit_best_effort(
        &current_actor(&st),
        if q.restore {
            "backup_uploaded_restored"
        } else {
            "backup_uploaded"
        },
        Some(&stack),
        Some(&filename),
    );

    Ok(Json(json!({
        "ok": true,
        "backup": BackupRecord {
            stack,
            filename,
            size_bytes: total,
            created_at: ts,
        },
        "restored": q.restore,
        "output": restore_output,
    })))
}

async fn list_stacks(State(st): State<AppState>) -> Result<Json<Vec<StackInfo>>, ApiError> {
    Ok(Json(stacks::list_stacks(&st.data_dir)?))
}

async fn deploy_stack(
    State(st): State<AppState>,
    Json(body): Json<DeployStackRequest>,
) -> Result<Json<Value>, ApiError> {
    let name = body.name.clone();
    let output = stacks::deploy_stack(&st.data_dir, body)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.learner.spawn_verify_resolution(
        st.db.clone(),
        st.docker.clone(),
        name.clone(),
        "Chỉnh sửa YAML & deploy lại stack",
    );
    st.db
        .audit_best_effort(&current_actor(&st), "stack_deploy", Some(&name), None);
    Ok(Json(json!({ "ok": true, "output": output })))
}

async fn delete_stack(
    State(st): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let output = stacks::remove_stack(&st.data_dir, &name)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db
        .audit_best_effort(&current_actor(&st), "stack_down", Some(&name), None);
    Ok(Json(json!({ "ok": true, "output": output })))
}

async fn quick_deploy(
    State(st): State<AppState>,
    Json(body): Json<stacks::QuickDeployRequest>,
) -> Result<Json<stacks::QuickDeployResult>, ApiError> {
    let template = body.template.clone();
    let mode = st.current_mode();
    if let Some(def) = stacks::find_def(&template) {
        let avail = st.metrics.latest().map(|m| m.mem_available);
        stacks::enforce_ram(
            def,
            avail,
            body.force_ram,
            body.lang.as_deref().unwrap_or("vi"),
        )
        .map_err(|e| ApiError::new(StatusCode::CONFLICT, e.to_string()))?;
    }
    let res = stacks::quick_deploy(&st.db, &st.docker, &st.data_dir, &mode, body)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "quick_deploy",
        Some(&res.stack),
        Some(&template),
    );
    Ok(Json(res))
}

// ---- assistant (chat + SSE stream + approve-to-run + verify) ----

fn assistant_env<'a>(st: &'a AppState, mode: &'a str) -> assistant::Env<'a> {
    assistant::Env {
        db: &st.db,
        docker: &st.docker,
        data_dir: st.data_dir.as_path(),
        mode,
        metrics: st.metrics.as_ref(),
    }
}

fn persist_chat_turn(db: &Db, user_msg: &str, reply: &ChatReply) {
    let _ = db.append_chat_message("user", user_msg, "", "[]", "[]", "[]");
    let trace_json = serde_json::to_string(&reply.tool_trace).unwrap_or_else(|_| "[]".into());
    let plan_json = serde_json::to_string(&reply.actions).unwrap_or_else(|_| "[]".into());
    let followups_json = serde_json::to_string(&reply.followups).unwrap_or_else(|_| "[]".into());
    let _ = db.append_chat_message(
        "assistant",
        &reply.reply,
        &reply.lane,
        &trace_json,
        &plan_json,
        &followups_json,
    );
}

fn resolve_chat_history(db: &Db, supplied: Vec<ChatMsg>) -> Vec<ChatMsg> {
    if !supplied.is_empty() {
        return supplied;
    }
    db.list_chat_messages(10)
        .unwrap_or_default()
        .into_iter()
        .map(|r| ChatMsg {
            role: r.role,
            content: r.content,
        })
        .collect()
}

#[derive(Debug, Deserialize)]
struct ChatRequest {
    message: String,
    #[serde(default)]
    history: Vec<ChatMsg>,
    #[serde(default)]
    lang: Option<String>,
}

async fn chat_history(State(st): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    let rows = st.db.list_chat_messages(50)?;
    let out = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "ts": r.ts,
                "role": r.role,
                "content": r.content,
                "lane": r.lane,
                "tool_trace": serde_json::from_str::<Value>(&r.trace_json).unwrap_or_else(|_| json!([])),
                "actions": serde_json::from_str::<Value>(&r.plan_json).unwrap_or_else(|_| json!([])),
                "followups": serde_json::from_str::<Value>(&r.followups_json).unwrap_or_else(|_| json!([])),
            })
        })
        .collect();
    Ok(Json(out))
}

async fn clear_chat_history(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    st.db.clear_chat_messages()?;
    Ok(Json(json!({ "ok": true })))
}

async fn chat(
    State(st): State<AppState>,
    Json(body): Json<ChatRequest>,
) -> Result<Json<ChatReply>, ApiError> {
    if body.message.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Tin nhắn trống"));
    }
    let lang = assistant::norm_lang(body.lang.as_deref());
    let mode = st.current_mode();
    let history = resolve_chat_history(&st.db, body.history);
    let reply = assistant::chat(&assistant_env(&st, &mode), lang, &history, &body.message)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_GATEWAY, e.to_string()))?;
    persist_chat_turn(&st.db, &body.message, &reply);
    Ok(Json(reply))
}

async fn chat_stream(
    State(st): State<AppState>,
    Json(body): Json<ChatRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    if body.message.trim().is_empty() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Tin nhắn trống"));
    }
    let lang = assistant::norm_lang(body.lang.as_deref());
    let history = resolve_chat_history(&st.db, body.history);
    let (sse_tx, sse_rx) = mpsc::channel::<Event>(24);
    let (step_tx, mut step_rx) = mpsc::channel::<assistant::ToolTraceStep>(16);

    let st_bg = st.clone();
    let msg_bg = body.message.clone();
    let lang_bg = lang.to_string();
    let mode_bg = st.current_mode();

    tokio::spawn(async move {
        let forward_tx = sse_tx.clone();
        let fwd = tokio::spawn(async move {
            while let Some(step) = step_rx.recv().await {
                if let Ok(ev) = Event::default().event("step").json_data(&step) {
                    if forward_tx.send(ev).await.is_err() {
                        break;
                    }
                }
            }
        });
        let env = assistant_env(&st_bg, &mode_bg);
        let res =
            assistant::chat_with_progress(&env, &lang_bg, &history, &msg_bg, Some(step_tx)).await;
        let _ = fwd.await;
        match res {
            Ok(reply) => {
                persist_chat_turn(&st_bg.db, &msg_bg, &reply);
                if let Ok(ev) = Event::default().event("done").json_data(&reply) {
                    let _ = sse_tx.send(ev).await;
                }
            }
            Err(e) => {
                if let Ok(ev) = Event::default()
                    .event("error")
                    .json_data(json!({ "error": e.to_string() }))
                {
                    let _ = sse_tx.send(ev).await;
                }
            }
        }
    });

    let stream = futures_util::stream::unfold(sse_rx, |mut rx| async move {
        rx.recv().await.map(|ev| (Ok::<Event, Infallible>(ev), rx))
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

#[derive(Debug, Deserialize)]
struct ExecuteRequest {
    actions: Vec<PlannedAction>,
    #[serde(default)]
    lang: Option<String>,
}

async fn chat_execute(
    State(st): State<AppState>,
    Json(body): Json<ExecuteRequest>,
) -> Result<Json<Value>, ApiError> {
    if body.actions.is_empty() || body.actions.len() > 5 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Danh sách hành động không hợp lệ",
        ));
    }
    let lang = assistant::norm_lang(body.lang.as_deref());
    let mode = st.current_mode();
    let env = assistant_env(&st, &mode);
    let actor = current_actor(&st);
    let mut results: Vec<ActionResult> = Vec::new();

    for action in &body.actions {
        // Re-validate against live state for every action: the client is never trusted.
        let ctx = assistant::Ctx::load(&env).await;
        let summary = match assistant::validate(action, &ctx, lang) {
            Ok(s) => s,
            Err(e) => {
                results.push(ActionResult {
                    summary: action.kind().to_string(),
                    ok: false,
                    message: e,
                    verified: None,
                    verify_note: None,
                });
                continue;
            }
        };
        match assistant::execute(action, &env, &ctx, lang).await {
            Ok(message) => {
                st.db.audit_best_effort(
                    &actor,
                    &format!("assistant_{}", action.kind()),
                    Some(&action.target()),
                    None,
                );
                let (verified, verify_note) = assistant::verify_action(action, &env, lang).await;
                if verified != Some(false)
                    && matches!(
                        action,
                        PlannedAction::ContainerAction { .. }
                            | PlannedAction::DeployTemplate { .. }
                            | PlannedAction::UpdateStack { .. }
                            | PlannedAction::RollbackStack { .. }
                    )
                {
                    st.learner.spawn_verify_resolution(
                        st.db.clone(),
                        st.docker.clone(),
                        action.target(),
                        summary.clone(),
                    );
                }
                results.push(ActionResult {
                    summary,
                    ok: true,
                    message,
                    verified,
                    verify_note,
                });
            }
            Err(e) => results.push(ActionResult {
                summary,
                ok: false,
                message: e.to_string(),
                verified: Some(false),
                verify_note: None,
            }),
        }
    }

    let final_ctx = assistant::Ctx::load(&env).await;
    let followups = assistant::followup_suggestions(&body.actions, &results, &final_ctx, lang);
    let summary_lines: Vec<String> = results
        .iter()
        .map(|r| {
            format!(
                "{} {}: {}",
                if r.ok { "✓" } else { "✗" },
                r.summary,
                r.message
            )
        })
        .collect();
    let fups_json = serde_json::to_string(&followups).unwrap_or_else(|_| "[]".into());
    let _ = st.db.append_chat_message(
        "assistant",
        &summary_lines.join("\n"),
        "execute",
        "[]",
        "[]",
        &fups_json,
    );

    Ok(Json(json!({ "results": results, "followups": followups })))
}

// ---- knowledge base & self-learning memory ----

#[derive(Debug, Default, Deserialize)]
struct KbQuery {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    lang: Option<String>,
}

async fn get_kb(
    State(st): State<AppState>,
    Query(query): Query<KbQuery>,
) -> Result<Json<Value>, ApiError> {
    let lang = assistant::norm_lang(query.lang.as_deref());
    let q = query.q.as_deref().unwrap_or("").trim();
    let static_cards = if q.is_empty() {
        tiny_core::kb::list_static_cards(lang)
    } else {
        tiny_core::kb::search_static(q, lang, 25)
    };
    let playbooks = tiny_core::kb::list_playbook_views(lang);
    let learned: Vec<LearnedKbRecord> = if q.is_empty() {
        st.db.list_kb_learned(500)?
    } else {
        st.db.search_kb_learned(q, None, 100)?
    };
    let total_learned = st.db.list_kb_learned(500)?.len();
    Ok(Json(json!({
        "static_cards": static_cards,
        "playbooks": playbooks,
        "learned": learned,
        "stats": {
            "playbooks": tiny_core::kb::PLAYBOOKS.len(),
            "symptoms": tiny_core::kb::SYMPTOMS.len(),
            "learned": total_learned,
        }
    })))
}

#[derive(Debug, Deserialize)]
struct AddLearnedKbRequest {
    title: String,
    #[serde(default)]
    symptom: String,
    solution: String,
    #[serde(default)]
    app_hint: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    fingerprint: String,
}

async fn add_kb_learned(
    State(st): State<AppState>,
    Json(body): Json<AddLearnedKbRequest>,
) -> Result<Json<LearnedKbRecord>, ApiError> {
    let rec = st
        .db
        .upsert_kb_learned(&LearnedKbInput {
            fingerprint: body.fingerprint,
            app_hint: body.app_hint,
            title: body.title,
            symptom: body.symptom,
            solution: body.solution,
            source: body.source,
        })
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "kb_learned_saved",
        Some(&rec.title),
        Some(&rec.source),
    );
    Ok(Json(rec))
}

#[derive(Debug, Deserialize)]
struct UpdateLearnedKbRequest {
    title: String,
    #[serde(default)]
    symptom: String,
    solution: String,
    #[serde(default)]
    app_hint: String,
}

async fn update_kb_learned(
    State(st): State<AppState>,
    Path(id): Path<i64>,
    Json(body): Json<UpdateLearnedKbRequest>,
) -> Result<Json<Value>, ApiError> {
    let updated = st
        .db
        .update_kb_learned(
            id,
            &body.title,
            &body.symptom,
            &body.solution,
            &body.app_hint,
        )
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    if !updated {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "Không tìm thấy mục ghi nhớ",
        ));
    }
    st.db.audit_best_effort(
        &current_actor(&st),
        "kb_learned_updated",
        Some(&id.to_string()),
        None,
    );
    Ok(Json(json!({ "ok": true })))
}

async fn delete_kb_learned(
    State(st): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let deleted = st.db.delete_kb_learned(id)?;
    if deleted {
        st.db.audit_best_effort(
            &current_actor(&st),
            "kb_learned_deleted",
            Some(&id.to_string()),
            None,
        );
    }
    Ok(Json(json!({ "ok": deleted })))
}

// ---- API tokens, source deploy & HTTP MCP ----

async fn list_api_tokens(
    State(st): State<AppState>,
) -> Result<Json<Vec<ApiTokenRecord>>, ApiError> {
    Ok(Json(st.db.list_api_tokens()?))
}

#[derive(Debug, Deserialize)]
struct CreateTokenRequest {
    name: String,
    scope: TokenScope,
    #[serde(default)]
    ttl_days: Option<u64>,
}

async fn create_api_token(
    State(st): State<AppState>,
    Json(body): Json<CreateTokenRequest>,
) -> Result<Json<Value>, ApiError> {
    let (raw_token, prefix, hash) = auth::new_api_token()?;
    let expires_at = body
        .ttl_days
        .filter(|&d| d > 0)
        .map(|d| now_unix() + (d.min(3650) as i64) * 86_400);
    let rec = st
        .db
        .create_api_token(&body.name, &prefix, &hash, body.scope.as_str(), expires_at)
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.db.audit_best_effort(
        &current_actor(&st),
        "api_token_created",
        Some(&rec.name),
        Some(&rec.scope),
    );
    Ok(Json(json!({
        "token": raw_token,
        "record": rec,
    })))
}

async fn delete_api_token(
    State(st): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Value>, ApiError> {
    let deleted = st.db.delete_api_token(id)?;
    if deleted {
        st.db.audit_best_effort(
            &current_actor(&st),
            "api_token_revoked",
            Some(&id.to_string()),
            None,
        );
    }
    Ok(Json(json!({ "ok": deleted })))
}

async fn deploy_source_http(
    State(st): State<AppState>,
    Path(name): Path<String>,
    Json(mut body): Json<DeploySourceRequest>,
) -> Result<Json<stacks::DeploySourceResult>, ApiError> {
    body.name = name.clone();
    let mode = st.current_mode();
    let res = stacks::deploy_source(&st.db, &st.docker, &st.data_dir, &mode, body)
        .await
        .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
    st.learner.spawn_verify_resolution(
        st.db.clone(),
        st.docker.clone(),
        name,
        "Build & deploy mã nguồn từ API",
    );
    st.db.audit_best_effort(
        &current_actor(&st),
        "source_deploy",
        Some(&res.stack),
        res.url.as_deref(),
    );
    Ok(Json(res))
}

fn check_mcp_request_safety(peer: SocketAddr, headers: &HeaderMap) -> Option<Response> {
    let cross_site = headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("cross-site"));
    if headers.contains_key(header::ORIGIN) || cross_site {
        return Some(with_mcp_security_headers(
            ApiError::new(
                StatusCode::FORBIDDEN,
                "Trình duyệt cross-origin không được phép",
            )
            .into_response(),
        ));
    }
    if peer.ip().is_loopback() {
        if let Some(proto) = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
        {
            if !proto.trim().eq_ignore_ascii_case("https") {
                return Some(with_mcp_security_headers(
                    ApiError::new(StatusCode::FORBIDDEN, "Yêu cầu HTTPS cho MCP endpoint")
                        .into_response(),
                ));
            }
        }
    }
    None
}

fn with_mcp_security_headers(mut resp: Response) -> Response {
    let h = resp.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp
}

async fn mcp_method_not_allowed(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if let Some(err) = check_mcp_request_safety(peer, &headers) {
        return err;
    }
    let mut resp = (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST")],
        Json(json!({ "error": "Stateless Streamable HTTP: hãy gửi JSON-RPC qua POST" })),
    )
        .into_response();
    resp = with_mcp_security_headers(resp);
    resp
}

async fn mcp_delete_session(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if let Some(err) = check_mcp_request_safety(peer, &headers) {
        return err;
    }
    with_mcp_security_headers(StatusCode::NO_CONTENT.into_response())
}

async fn mcp_http(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Result<Response, ApiError> {
    mcp_http_inner(st, peer, headers, None, payload).await
}

async fn mcp_http_with_token(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Path(path_token): Path<String>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Result<Response, ApiError> {
    mcp_http_inner(st, peer, headers, Some(path_token), payload).await
}

async fn mcp_http_inner(
    st: AppState,
    peer: SocketAddr,
    headers: HeaderMap,
    path_token: Option<String>,
    payload: Value,
) -> Result<Response, ApiError> {
    if let Some(err) = check_mcp_request_safety(peer, &headers) {
        return Ok(err);
    }

    let ip = real_client_ip(peer, &headers);
    if let Err(wait) = st.limiter.check(ip) {
        let mins = wait.as_secs().div_ceil(60).max(1);
        return Ok(with_mcp_security_headers(
            ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                format!("Xác thực MCP sai quá nhiều lần. Thử lại sau {mins} phút"),
            )
            .into_response(),
        ));
    }

    let supplied_tok = path_token.or_else(|| auth::bearer_token(&headers));
    let (scope, actor) = if let Some(tok) = supplied_tok {
        if !auth::is_valid_tp_token_shape(&tok) {
            st.limiter.record_failure(ip);
            return Ok(with_mcp_security_headers(unauthorized()));
        }
        let hash = sha256_hex(tok.as_bytes());
        let Some(rec) = st.db.verify_api_token(&hash, now_unix())? else {
            st.limiter.record_failure(ip);
            return Ok(with_mcp_security_headers(unauthorized()));
        };
        st.limiter.record_success(ip);
        let scope = rec
            .scope
            .parse::<TokenScope>()
            .map_err(|e| ApiError::new(StatusCode::FORBIDDEN, e))?;
        (scope, format!("mcp:{}", rec.name))
    } else if let Some(tok) = auth::cookie_value(&headers, SESSION_COOKIE) {
        let hash = sha256_hex(tok.as_bytes());
        if !st.db.session_valid(&hash, now_unix())? {
            st.limiter.record_failure(ip);
            return Ok(with_mcp_security_headers(unauthorized()));
        }
        st.limiter.record_success(ip);
        (TokenScope::Admin, current_actor(&st))
    } else {
        st.limiter.record_failure(ip);
        return Ok(with_mcp_security_headers(unauthorized()));
    };

    let ctx = McpContext {
        db: st.db.clone(),
        docker: st.docker.clone(),
        data_dir: (*st.data_dir).clone(),
        mode: st.current_mode(),
        metrics: Some(st.metrics.clone()),
        learner: st.learner.clone(),
        scope,
        actor,
    };

    let resp = match mcp::handle_rpc(&ctx, payload).await {
        Some(body) => Json(body).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    };
    Ok(with_mcp_security_headers(resp))
}

// ---- startup ----

pub fn allowed_hosts(bind: SocketAddr, extra: Vec<String>) -> Vec<String> {
    let mut hosts: Vec<String> = guard::DEFAULT_ALLOWED_HOSTS
        .iter()
        .map(|s| s.to_string())
        .collect();
    let ip = bind.ip();
    if !ip.is_loopback() && !ip.is_unspecified() {
        hosts.push(ip.to_string());
    }
    hosts.extend(extra.into_iter().map(|h| h.to_ascii_lowercase()));
    hosts.sort();
    hosts.dedup();
    hosts
}

const CADDY_WATCH_INTERVAL: Duration = Duration::from_secs(60);

/// Keeps TinyPanel's routes alive in Caddy. Caddy holds `/load`ed config only in memory, so a
/// Caddy restart (reboot, apt upgrade) silently drops the HTTPS panel route. Runs once at
/// startup and then every minute; Standalone mode only (Sidecar never touches 80/443).
async fn caddy_watchdog(db: Db, docker: DockerService, cli_mode: String) {
    let mut tick = tokio::time::interval(CADDY_WATCH_INTERVAL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_err: Option<String> = None;
    loop {
        tick.tick().await;
        if commands::effective_mode(&db, &cli_mode) != "standalone" {
            continue;
        }
        match caddy::ensure_synced(caddy::DEFAULT_ADMIN_URL, &db, &docker).await {
            Ok(state) => {
                if state == caddy::SyncState::Resynced {
                    tracing::warn!(
                        "Caddy lost TinyPanel config (likely restarted); routes re-synced"
                    );
                }
                last_err = None;
            }
            Err(e) => {
                let msg = format!("{e:#}");
                if last_err.as_deref() != Some(msg.as_str()) {
                    tracing::warn!(error = %msg, "failed to re-sync Caddy routes");
                    last_err = Some(msg);
                }
            }
        }
    }
}

pub async fn serve(opts: ServeOptions) -> Result<()> {
    let bind = opts.bind;
    if !bind.ip().is_loopback() {
        tracing::warn!(%bind, "panel đang mở ra ngoài localhost — hãy đặt sau HTTPS");
    }

    let db = Db::open_in_dir(&opts.data_dir)?;
    commands::ensure_admin(&db, &opts.data_dir)?;
    {
        let db = db.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(3600));
            loop {
                tick.tick().await;
                if let Err(e) = db.purge_expired_sessions(now_unix()) {
                    tracing::warn!(error = %e, "không dọn được phiên hết hạn");
                }
            }
        });
    }

    let store = Arc::new(MetricsStore::default());
    metrics::spawn_sampler(store.clone());

    let docker = DockerService::connect();
    match docker.ping().await {
        Ok(()) => tracing::info!("đã kết nối Docker"),
        Err(e) => tracing::warn!(error = %e, "Docker chưa sẵn sàng, các API container sẽ trả 503"),
    }
    let initial_mode = commands::effective_mode(&db, &opts.mode);
    tokio::spawn(caddy_watchdog(
        db.clone(),
        docker.clone(),
        opts.mode.clone(),
    ));
    let learner = IncidentTracker::default();
    alerts::spawn_watchers(db.clone(), docker.clone(), store.clone(), learner.clone());
    crate::sitewatch::spawn(db.clone(), opts.mode.clone());

    let state = AppState {
        metrics: store,
        docker,
        db,
        limiter: Arc::new(RateLimiter::default()),
        allowed_hosts: Arc::new(std::sync::RwLock::new(allowed_hosts(
            bind,
            opts.allow_hosts.clone(),
        ))),
        base_bind: bind,
        extra_hosts: opts.allow_hosts,
        data_dir: Arc::new(opts.data_dir),
        secure_cookie: opts.secure_cookie,
        mode: Arc::new(std::sync::RwLock::new(initial_mode)),
        learner,
    };
    state.rebuild_allowed_hosts();

    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .with_context(|| format!("không bind được {bind}"))?;
    tracing::info!(%bind, "tiny-agent đang chạy");
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    .context("server lỗi")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::request::Builder;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    const PASSWORD: &str = "test-password-123";

    fn test_state() -> AppState {
        let db = Db::open_in_memory().unwrap();
        db.set_admin("admin", &auth::hash_password(PASSWORD).unwrap())
            .unwrap();
        let bind: SocketAddr = "127.0.0.1:7878".parse().unwrap();
        AppState {
            metrics: Arc::new(MetricsStore::default()),
            docker: DockerService::unavailable("test"),
            db,
            limiter: Arc::new(RateLimiter::default()),
            allowed_hosts: Arc::new(std::sync::RwLock::new(allowed_hosts(bind, vec![]))),
            base_bind: bind,
            extra_hosts: vec![],
            data_dir: Arc::new(std::env::temp_dir()),
            secure_cookie: false,
            mode: Arc::new(std::sync::RwLock::new("sidecar".to_string())),
            learner: IncidentTracker::default(),
        }
    }

    fn req(method: &str, uri: &str) -> Builder {
        let peer: SocketAddr = "127.0.0.1:50000".parse().unwrap();
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7878")
            .extension(ConnectInfo(peer))
    }

    async fn send(app: &Router, r: Request<Body>) -> (StatusCode, HeaderMap, Value) {
        let resp = app.clone().oneshot(r).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            headers,
            serde_json::from_slice(&body).unwrap_or(Value::Null),
        )
    }

    fn login_req(username: &str, password: &str) -> Request<Body> {
        req("POST", "/api/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "username": username, "password": password }).to_string(),
            ))
            .unwrap()
    }

    /// Logs in and returns the `Cookie` header value.
    async fn login(app: &Router) -> String {
        let (status, headers, _) = send(app, login_req("admin", PASSWORD)).await;
        assert_eq!(status, StatusCode::OK);
        let set_cookie = headers[header::SET_COOKIE].to_str().unwrap();
        set_cookie.split(';').next().unwrap().to_string()
    }

    #[tokio::test]
    async fn health_is_public() {
        let app = router(test_state());
        let (status, _, v) =
            send(&app, req("GET", "/api/health").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["status"], "ok");
    }

    #[tokio::test]
    async fn ui_index_is_embedded_and_api_404_is_not_masked() {
        let app = router(test_state());
        let resp = app
            .clone()
            .oneshot(req("GET", "/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ct = resp.headers()[header::CONTENT_TYPE].to_str().unwrap();
        assert!(ct.contains("text/html"), "unexpected content-type: {ct}");

        let resp = app
            .oneshot(
                req("GET", "/api/does-not-exist")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn guard_rejects_foreign_host_and_origin() {
        let app = router(test_state());
        let r = Request::builder()
            .uri("/api/health")
            .header(header::HOST, "evil.example:7878")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, r).await.0, StatusCode::FORBIDDEN);
        let r = req("POST", "/api/auth/login")
            .header(header::ORIGIN, "https://evil.example")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, r).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn protected_routes_need_session() {
        let app = router(test_state());
        for uri in [
            "/api/containers",
            "/api/metrics/live",
            "/api/host",
            "/api/audit",
        ] {
            let (status, _, _) = send(&app, req("GET", uri).body(Body::empty()).unwrap()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        }
        let r = req("GET", "/api/containers")
            .header(header::COOKIE, "tiny_session=forged")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, r).await.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn login_session_logout_flow() {
        let st = test_state();
        let app = router(st.clone());

        let (status, _, _) = send(&app, login_req("admin", "wrong-password")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, _, _) = send(&app, login_req("root", PASSWORD)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "wrong username");

        let cookie = login(&app).await;
        let authed = |uri: &str, method: &str| {
            req(method, uri)
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap()
        };

        let (_, _, v) = send(&app, authed("/api/auth/status", "GET")).await;
        assert_eq!(v["authenticated"], true);
        // Passed auth; Docker itself is unavailable in tests.
        let (status, _, _) = send(&app, authed("/api/containers", "GET")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

        let (status, headers, _) = send(&app, authed("/api/auth/logout", "POST")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0"));
        let (status, _, _) = send(&app, authed("/api/containers", "GET")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let actions: Vec<String> = st
            .db
            .list_audit(10)
            .unwrap()
            .into_iter()
            .map(|e| e.action)
            .collect();
        assert_eq!(actions, ["logout", "login", "login_failed", "login_failed"]);
        assert_eq!(st.db.verify_audit_chain().unwrap(), AuditCheck::Intact(4));
    }

    #[tokio::test]
    async fn brute_force_is_throttled() {
        let app = router(test_state());
        for _ in 0..5 {
            assert_eq!(
                send(&app, login_req("admin", "nope-nope-nope")).await.0,
                StatusCode::UNAUTHORIZED
            );
        }
        // Locked out even with the right password.
        let (status, _, v) = send(&app, login_req("admin", PASSWORD)).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert!(v["error"].as_str().unwrap().contains("phút"));
    }

    #[tokio::test]
    async fn change_password_revokes_sessions() {
        let st = test_state();
        let app = router(st.clone());
        let cookie = login(&app).await;
        let change = |current: &str, new: &str| {
            req("POST", "/api/auth/password")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "current_password": current, "new_password": new }).to_string(),
                ))
                .unwrap()
        };
        assert_eq!(
            send(&app, change(PASSWORD, "short")).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            send(&app, change("bad-current-pw", "a-brand-new-password"))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        let (status, _, v) = send(&app, change(PASSWORD, "a-brand-new-password")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["relogin"], true);

        let r = req("GET", "/api/host")
            .header(header::COOKIE, cookie.clone())
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, r).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(
            send(&app, login_req("admin", PASSWORD)).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            send(&app, login_req("admin", "a-brand-new-password"))
                .await
                .0,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn invalid_action_and_ref() {
        let app = router(test_state());
        let cookie = login(&app).await;
        let r = req("POST", "/api/containers/api/actions/rm")
            .header(header::COOKIE, cookie.clone())
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, r).await.0, StatusCode::BAD_REQUEST);
        let r = req("GET", "/api/containers/..%2Fetc")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, r).await.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn metrics_not_ready_then_ready() {
        let st = test_state();
        let app = router(st.clone());
        let cookie = login(&app).await;
        let live = || {
            req("GET", "/api/metrics/live")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap()
        };
        assert_eq!(send(&app, live()).await.0, StatusCode::SERVICE_UNAVAILABLE);
        st.metrics.set_latest(metrics::Sampler::new().sample());
        assert_eq!(send(&app, live()).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn ai_settings_api_masks_key() {
        let app = router(test_state());
        let cookie = login(&app).await;

        let (status, _, v) = send(
            &app,
            req("GET", "/api/settings/ai")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["configured"], false);

        let (status, _, v) = send(
            &app,
            req("PUT", "/api/settings/ai")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "provider": "gemini", "api_key": "AIzaSySecret123456" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["configured"], true);
        assert_eq!(v["key_preview"], "AIza...3456");
        assert!(v.get("api_key").is_none());
    }

    #[tokio::test]
    async fn templates_and_chat_endpoints_work() {
        let app = router(test_state());
        let cookie = login(&app).await;

        let (status, _, v) = send(
            &app,
            req("GET", "/api/templates")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let arr = v.as_array().unwrap();
        assert!(arr.len() >= 15);
        assert!(arr[0]["category"].is_string() && arr[0]["icon"].is_string());

        let (status, _, v) = send(
            &app,
            req("POST", "/api/chat")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "message": "cài n8n", "lang": "vi" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["fallback"], true);
        let actions = v["actions"].as_array().unwrap();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0]["action"]["type"], "deploy_template");

        let (status, _, v) = send(
            &app,
            req("POST", "/api/chat/execute")
                .header(header::COOKIE, cookie)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "lang": "vi",
                        "actions": [{ "type": "container_action", "container": "nonexistent", "action": "restart" }]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["results"][0]["ok"], false);
    }

    #[tokio::test]
    async fn mode_can_be_switched_via_api() {
        let app = router(test_state());
        let cookie = login(&app).await;

        let (_, _, v) = send(
            &app,
            req("GET", "/api/host")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(v["mode"], "sidecar");

        let (status, _, _) = send(
            &app,
            req("PUT", "/api/settings/mode")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "mode": "invalid" }).to_string()))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _, v) = send(
            &app,
            req("PUT", "/api/settings/mode")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({ "mode": "standalone" }).to_string()))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["mode"], "standalone");

        let (_, _, v) = send(
            &app,
            req("GET", "/api/domains")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(v["mode"], "standalone");

        let (status, _, sec) = send(
            &app,
            req("POST", "/api/stacks/security-check")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "compose_yml": "services:\n  web:\n    image: nginx:alpine\n    ports:\n      - \"8080:80\"\n" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(sec["blockers"].as_array().unwrap().is_empty());
        assert!(!sec["warnings"].as_array().unwrap().is_empty());
        assert!(sec["hardened_yml"]
            .as_str()
            .unwrap()
            .contains("127.0.0.1:8080:80"));

        let (status, _, b) = send(
            &app,
            req("GET", "/api/backups")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(b.is_array());

        let (status, _, _) = send(
            &app,
            req("GET", "/api/backups/wp/..%2Fx.tar.gz")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn allowed_hosts_include_bind_ip_and_extra() {
        let h = allowed_hosts(
            "10.0.0.5:7878".parse().unwrap(),
            vec!["Panel.Example.com".into()],
        );
        assert!(h.contains(&"10.0.0.5".to_string()));
        assert!(h.contains(&"panel.example.com".to_string()));
        assert!(h.contains(&"127.0.0.1".to_string()));
    }

    #[tokio::test]
    async fn kb_and_offline_chat_endpoints_work() {
        let app = router(test_state());
        let cookie = login(&app).await;

        let (status, _, kb) = send(
            &app,
            req("GET", "/api/kb?lang=vi")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(kb["stats"]["playbooks"], 18);
        assert!(kb["stats"]["symptoms"].as_u64().unwrap() >= 40);

        let (status, _, search_kb) = send(
            &app,
            req("GET", "/api/kb?q=mat+khau+filebrowser&lang=vi")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(search_kb["static_cards"][0]["id"], "filebrowser");

        let (status, _, saved) = send(
            &app,
            req("POST", "/api/kb/learned")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "title": "Fix Umami 502",
                        "symptom": "password=mySecretPw123 DB boot slow",
                        "solution": "Wait 10s then restart umami",
                        "app_hint": "umami",
                        "source": "manual",
                        "fingerprint": "manual:umami-502"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(!saved["symptom"].as_str().unwrap().contains("mySecretPw123"));
        let id = saved["id"].as_i64().unwrap();

        let (status, _, saved2) = send(
            &app,
            req("POST", "/api/kb/learned")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "title": "Fix Umami 502",
                        "symptom": "slow boot",
                        "solution": "Wait 10s then restart umami",
                        "app_hint": "umami",
                        "source": "manual",
                        "fingerprint": "manual:umami-502"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(saved2["verified_count"], 2);

        let (status, _, _) = send(
            &app,
            req("PUT", &format!("/api/kb/learned/{id}"))
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "title": "Fix Umami 502 Updated",
                        "symptom": "slow",
                        "solution": "Wait 15s",
                        "app_hint": "umami"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _, chat_rep) = send(
            &app,
            req("POST", "/api/chat")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "message": "mật khẩu mặc định umami là gì?", "lang": "vi" })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(chat_rep["fallback"], true);
        assert!(chat_rep["reply"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("umami"));

        let (status, _, del) = send(
            &app,
            req("DELETE", &format!("/api/kb/learned/{id}"))
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(del["ok"], true);
    }

    #[tokio::test]
    async fn mcp_http_and_scoped_tokens_work() {
        let app = router(test_state());
        let cookie = login(&app).await;

        // Unauthenticated MCP must fail with 401.
        let (status, _, _) = send(
            &app,
            req("POST", "/api/mcp")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        // Mint a read-only API token.
        let (status, _, created) = send(
            &app,
            req("POST", "/api/tokens")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "name": "antigravity-read", "scope": "read", "ttl_days": 30 })
                        .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let raw_tok = created["token"].as_str().unwrap().to_string();
        assert!(raw_tok.starts_with("tp_"));
        let tok_id = created["record"]["id"].as_i64().unwrap();

        // Listing tokens must never expose the raw token or hash.
        let (status, _, list) = send(
            &app,
            req("GET", "/api/tokens")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let item = &list.as_array().unwrap()[0];
        assert!(item.get("token").is_none());
        assert!(item.get("token_hash").is_none());

        // Remote Host header allowed on /api/mcp with valid Bearer tp_ token (no Origin).
        let peer: SocketAddr = "127.0.0.1:50000".parse().unwrap();
        let mcp_req = |body: Value| {
            Request::builder()
                .method("POST")
                .uri("/api/mcp")
                .header(header::HOST, "panel.remote.example")
                .header(header::AUTHORIZATION, format!("Bearer {raw_tok}"))
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(peer))
                .body(Body::from(body.to_string()))
                .unwrap()
        };

        let (status, _, init) = send(
            &app,
            mcp_req(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(init["result"]["serverInfo"]["name"], "tinypanel");

        // Notification -> 202 Accepted.
        let (status, _, _) = send(
            &app,
            mcp_req(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);

        // Read token can search KB.
        let (status, _, kb) = send(
            &app,
            mcp_req(json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "tiny_search_kb", "arguments": { "query": "umami", "lang": "vi" } }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(kb["result"]["isError"], false);

        // Read token must be blocked from deploying.
        let (status, _, denied) = send(
            &app,
            mcp_req(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "tiny_quick_deploy", "arguments": { "template": "n8n" } }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(denied["result"]["isError"], true);

        // Revoking token immediately locks out /api/mcp.
        let (status, _, _) = send(
            &app,
            req("DELETE", &format!("/api/tokens/{tok_id}"))
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _, _) = send(
            &app,
            mcp_req(json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" })),
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn panel_domain_updates_host_guard_and_enforces_https_mcp() {
        let state = test_state();
        let (raw_tok, _, _) = {
            let (raw, prefix, hash) = auth::new_api_token().unwrap();
            state
                .db
                .create_api_token("magic", &prefix, &hash, "admin", None)
                .unwrap();
            (raw, prefix, hash)
        };
        let panel_host = "tp-deadbeef.1-2-3-4.sslip.io";
        state
            .db
            .set_setting(caddy::PANEL_DOMAIN_KEY, panel_host)
            .unwrap();
        state.rebuild_allowed_hosts();

        let app = router(state);
        let loopback: SocketAddr = "127.0.0.1:50000".parse().unwrap();
        let remote_peer: SocketAddr = "203.0.113.99:50000".parse().unwrap();

        // 1. Dynamic host guard allows panel_host and blocks unknown Host.
        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("GET")
                .uri("/api/health")
                .header(header::HOST, panel_host)
                .extension(ConnectInfo(loopback))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("GET")
                .uri("/api/health")
                .header(header::HOST, "evil.attacker.example")
                .extension(ConnectInfo(loopback))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        // 2. HTTPS forwarded proto via loopback sets Secure on session cookie.
        let (status, headers, _) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header("x-real-client-ip", "198.51.100.42")
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(
                    json!({ "username": "admin", "password": PASSWORD }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(headers[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .ends_with("; Secure"));

        // 3. Direct non-loopback peer cannot spoof X-Real-Client-Ip or X-Forwarded-Proto.
        let mut spoofed_headers = HeaderMap::new();
        spoofed_headers.insert(
            "x-real-client-ip",
            HeaderValue::from_static("198.51.100.77"),
        );
        spoofed_headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert_eq!(
            real_client_ip(remote_peer, &spoofed_headers),
            remote_peer.ip()
        );
        assert!(!is_https_request(remote_peer, &spoofed_headers, false));
        assert_eq!(
            real_client_ip(loopback, &spoofed_headers),
            "198.51.100.77".parse::<IpAddr>().unwrap()
        );
        assert!(is_https_request(loopback, &spoofed_headers, false));

        // 4. GET returns 405 Allow: POST, DELETE returns 204, security headers set.
        let (status, headers, _) = send(
            &app,
            Request::builder()
                .method("GET")
                .uri(format!("/api/mcp/{raw_tok}"))
                .header(header::HOST, panel_host)
                .extension(ConnectInfo(loopback))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(headers[header::ALLOW], "POST");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");

        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/mcp/{raw_tok}"))
                .header(header::HOST, panel_host)
                .extension(ConnectInfo(loopback))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);

        // 5. Cross-origin / Sec-Fetch-Site: cross-site / plain-HTTP proxy requests rejected 403.
        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/mcp/{raw_tok}"))
                .header(header::HOST, panel_host)
                .header(header::ORIGIN, "https://evil.com")
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/mcp/{raw_tok}"))
                .header(header::HOST, panel_host)
                .header("sec-fetch-site", "cross-site")
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/mcp/{raw_tok}"))
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "http")
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        // 6. Valid Magic MCP URL over HTTPS negotiates Streamable HTTP 2025-03-26.
        let (status, headers, init) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/mcp/{raw_tok}"))
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header("x-real-client-ip", "203.0.113.10")
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": { "protocolVersion": "2025-03-26" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");

        // 7. Rate limiter locks brute-forced MCP tokens per real client IP without affecting others.
        let bad_tok = "tp_WrongToken0000000000000000000000";
        for _ in 0..5 {
            let (status, _, _) = send(
                &app,
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/mcp/{bad_tok}"))
                    .header(header::HOST, panel_host)
                    .header("x-forwarded-proto", "https")
                    .header("x-real-client-ip", "198.51.100.88")
                    .header(header::CONTENT_TYPE, "application/json")
                    .extension(ConnectInfo(loopback))
                    .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                    .unwrap(),
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/mcp/{raw_tok}"))
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header("x-real-client-ip", "198.51.100.88")
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);

        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/mcp/{raw_tok}"))
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header("x-real-client-ip", "203.0.113.10")
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn stealth_entrance_hides_public_ui_and_enforces_15m_onboarding() {
        let state = test_state();
        let panel_host = "tp-deadbeef.1-1-1-1.sslip.io";
        state
            .db
            .set_setting(caddy::PANEL_DOMAIN_KEY, panel_host)
            .unwrap();
        let (slug, _secret) = caddy::ensure_entrance(&state.db).unwrap();
        let (raw_mcp_tok, prefix, hash) = auth::new_api_token().unwrap();
        state
            .db
            .create_api_token("mcp-stealth", &prefix, &hash, "read", None)
            .unwrap();
        state.rebuild_allowed_hosts();

        let db_handle = state.db.clone();
        let app = router(state);
        let loopback: SocketAddr = "127.0.0.1:50000".parse().unwrap();

        let public_get = |uri: &str, cookies: Option<&str>| {
            let mut b = Request::builder()
                .method("GET")
                .uri(uri)
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header("x-real-client-ip", "203.0.113.55")
                .extension(ConnectInfo(loopback));
            if let Some(c) = cookies {
                b = b.header(header::COOKIE, c);
            }
            b.body(Body::empty()).unwrap()
        };

        // 1. Public UI & API paths return empty 404 without tiny_gate cookie.
        for path in [
            "/",
            "/api/health",
            "/api/auth/status",
            "/wrongslug123",
            "/assets/app.js",
        ] {
            let resp = app.clone().oneshot(public_get(path, None)).await.unwrap();
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "path={path}");
            assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            assert!(bytes.is_empty(), "404 must return 0 bytes for {path}");
        }

        // 2. Direct loopback SSH tunnel still bypasses stealth gate.
        let (status, _, _) =
            send(&app, req("GET", "/api/health").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);

        // 3. Magic MCP URL bypasses stealth gate independently.
        let (status, _, _) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri(format!("/api/mcp/{raw_mcp_tok}"))
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // 4. GET /<slug> sets tiny_gate + redirects 303 -> /; unauthenticated status hides entrance_url.
        let resp = app
            .clone()
            .oneshot(public_get(&format!("/{slug}"), None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::SEE_OTHER);
        assert_eq!(resp.headers()[header::LOCATION], "/");
        let gate_cookie_hdr = resp.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .to_string();
        assert!(gate_cookie_hdr.starts_with("tiny_gate=") && gate_cookie_hdr.ends_with("; Secure"));
        let gate_pair = gate_cookie_hdr.split(';').next().unwrap().to_string();

        let (status, _, st_json) =
            send(&app, public_get("/api/auth/status", Some(&gate_pair))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(st_json["authenticated"], false);
        assert!(st_json["entrance_url"].is_null());

        // 5. Log in and rotate entrance -> old tiny_gate becomes 404, response issues new valid tiny_gate.
        let (status, login_hdrs, _) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header("x-real-client-ip", "203.0.113.55")
                .header(header::COOKIE, &gate_pair)
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(
                    json!({ "username": "admin", "password": PASSWORD }).to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let sess_pair = login_hdrs[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        let (status, rot_hdrs, rot_body) = send(
            &app,
            Request::builder()
                .method("POST")
                .uri("/api/settings/entrance/rotate")
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header(header::COOKIE, format!("{gate_pair}; {sess_pair}"))
                .extension(ConnectInfo(loopback))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let new_slug = rot_body["entrance_slug"].as_str().unwrap().to_string();
        assert_ne!(new_slug, slug);
        let new_gate_pair = rot_hdrs[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        let (status, _, _) = send(&app, public_get("/api/health", Some(&gate_pair))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = send(&app, public_get("/api/health", Some(&new_gate_pair))).await;
        assert_eq!(status, StatusCode::OK);

        // 6. One-time 15m onboarding flow: GET /<new_slug>?setup=<tok> -> POST /api/auth/onboarding -> replay blocked.
        let (onb_slug, setup_tok, _exp) = caddy::create_onboarding_token(&db_handle, 15).unwrap();
        assert_eq!(onb_slug, new_slug);
        let resp = app
            .clone()
            .oneshot(public_get(&format!("/{new_slug}?setup={setup_tok}"), None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::SEE_OTHER);
        assert_eq!(resp.headers()[header::LOCATION], "/?onboarding=1");
        let set_cookies: Vec<String> = resp
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().split(';').next().unwrap().to_string())
            .collect();
        let onb_cookies = set_cookies.join("; ");

        let (status, _, st_onb) =
            send(&app, public_get("/api/auth/status", Some(&onb_cookies))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(st_onb["onboarding"], true);
        assert_eq!(
            st_onb["entrance_url"],
            format!("https://{panel_host}/{new_slug}")
        );

        let onb_req = || {
            Request::builder()
                .method("POST")
                .uri("/api/auth/onboarding")
                .header(header::HOST, panel_host)
                .header("x-forwarded-proto", "https")
                .header("x-real-client-ip", "203.0.113.55")
                .header(header::COOKIE, &onb_cookies)
                .header(header::CONTENT_TYPE, "application/json")
                .extension(ConnectInfo(loopback))
                .body(Body::from(
                    json!({ "new_password": "brand-new-password-456" }).to_string(),
                ))
                .unwrap()
        };
        let (status, onb_hdrs, _) = send(&app, onb_req()).await;
        assert_eq!(status, StatusCode::OK);
        assert!(onb_hdrs
            .get_all(header::SET_COOKIE)
            .iter()
            .any(|v| v.to_str().unwrap().starts_with("tiny_session=")));

        // Replaying the same onboarding setup cookie fails once consumed.
        let (status, _, _) = send(&app, onb_req()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        // 7. Expired onboarding locks even GET /<new_slug> to empty 404, while loopback SSH tunnel still works.
        caddy::create_onboarding_token(&db_handle, 15).unwrap();
        db_handle
            .set_setting(caddy::ONBOARDING_EXPIRES_KEY, &(now_unix() - 5).to_string())
            .unwrap();
        let (status, _, _) = send(&app, public_get(&format!("/{new_slug}"), None)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) =
            send(&app, req("GET", "/api/health").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn chat_history_persistence_redaction_and_sse_stream() {
        let app = router(test_state());
        let cookie = login(&app).await;

        // 1. /api/chat persists user + assistant messages with secret redaction & lane info.
        let (status, _, v) = send(
            &app,
            req("POST", "/api/chat")
                .header(header::COOKIE, cookie.clone())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "message": "cài n8n với mật khẩu password=MySecretPw99",
                        "lang": "vi"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["lane"], "kb_fast");
        assert_eq!(v["actions"][0]["risk"], "low");

        let (status, _, hist) = send(
            &app,
            req("GET", "/api/chat/history")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let arr = hist.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert!(!arr[0]["content"].as_str().unwrap().contains("MySecretPw99"));

        // 2. /api/chat/stream returns SSE stream with step + done events.
        let resp = app
            .clone()
            .oneshot(
                req("POST", "/api/chat/stream")
                    .header(header::COOKIE, cookie.clone())
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "message": "danh sach domain",
                            "lang": "vi"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ct = resp.headers()[header::CONTENT_TYPE].to_str().unwrap();
        assert!(ct.contains("text/event-stream"), "unexpected {ct}");
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("event: step"));
        assert!(text.contains("event: done"));
        assert!(text.contains("\"lane\":\"offline_tools\""));

        // 3. DELETE /api/chat/history clears the persistent thread.
        let (status, _, _) = send(
            &app,
            req("DELETE", "/api/chat/history")
                .header(header::COOKIE, cookie.clone())
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, _, hist2) = send(
            &app,
            req("GET", "/api/chat/history")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(hist2.as_array().unwrap().is_empty());
    }
}
