use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use sysinfo::System;
use tokio::sync::mpsc;

use crate::docker::{Action, ContainerDetail, ContainerView, DockerError, DockerService, LogLine};
use crate::guard;
use crate::metrics::{self, HistoryPoint, MetricsStore, Snapshot, LIVE_INTERVAL};

#[derive(Clone)]
pub struct AppState {
    pub metrics: Arc<MetricsStore>,
    pub docker: DockerService,
    pub allowed_hosts: Arc<Vec<String>>,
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

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/host", get(host_info))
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
        .layer(middleware::from_fn_with_state(state.clone(), guard_layer))
        .with_state(state)
}

async fn guard_layer(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if !guard::is_allowed(host, origin, &st.allowed_hosts) {
        return ApiError::new(StatusCode::FORBIDDEN, "Host/Origin không được phép").into_response();
    }
    next.run(req).await
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "version": tiny_core::VERSION }))
}

async fn host_info(State(st): State<AppState>) -> Json<Value> {
    Json(json!({
        "hostname": System::host_name(),
        "os": System::long_os_version(),
        "kernel": System::kernel_version(),
        "cpu_count": st.metrics.latest().map(|s| s.cpu_count),
        "version": tiny_core::VERSION,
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
    let action: Action = action
        .parse()
        .map_err(|e: String| ApiError::new(StatusCode::BAD_REQUEST, e))?;
    st.docker.action(&id, action).await?;
    tracing::info!(container = %id, ?action, "container action");
    Ok(Json(json!({ "ok": true })))
}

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

pub async fn serve(bind: SocketAddr, extra_hosts: Vec<String>) -> Result<()> {
    if !bind.ip().is_loopback() {
        tracing::warn!(%bind, "panel đang mở ra ngoài localhost — hãy đặt sau HTTPS");
    }

    let store = Arc::new(MetricsStore::default());
    metrics::spawn_sampler(store.clone());

    let docker = DockerService::connect();
    match docker.ping().await {
        Ok(()) => tracing::info!("đã kết nối Docker"),
        Err(e) => tracing::warn!(error = %e, "Docker chưa sẵn sàng, các API container sẽ trả 503"),
    }

    let state = AppState {
        metrics: store,
        docker,
        allowed_hosts: Arc::new(allowed_hosts(bind, extra_hosts)),
    };

    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .with_context(|| format!("không bind được {bind}"))?;
    tracing::info!(%bind, "tiny-agent đang chạy");
    axum::serve(listener, router(state))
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
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        AppState {
            metrics: Arc::new(MetricsStore::default()),
            docker: DockerService::unavailable("test"),
            allowed_hosts: Arc::new(allowed_hosts("127.0.0.1:7878".parse().unwrap(), vec![])),
        }
    }

    async fn call(req: Request<Body>) -> (StatusCode, Value) {
        let resp = router(test_state()).oneshot(req).await.unwrap();
        let status = resp.status();
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    fn get_req(uri: &str) -> axum::http::request::Builder {
        Request::builder()
            .uri(uri)
            .header(header::HOST, "127.0.0.1:7878")
    }

    #[tokio::test]
    async fn health_ok() {
        let (status, v) = call(get_req("/api/health").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(v["status"], "ok");
    }

    #[tokio::test]
    async fn rejects_foreign_host_and_origin() {
        let req = Request::builder()
            .uri("/api/health")
            .header(header::HOST, "evil.example:7878")
            .body(Body::empty())
            .unwrap();
        assert_eq!(call(req).await.0, StatusCode::FORBIDDEN);

        let req = get_req("/api/containers/x/actions/stop")
            .method("POST")
            .header(header::ORIGIN, "https://evil.example")
            .body(Body::empty())
            .unwrap();
        assert_eq!(call(req).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn docker_unavailable_is_503() {
        let (status, v) = call(get_req("/api/containers").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(v["error"].as_str().unwrap_or("").contains("Docker"));
    }

    #[tokio::test]
    async fn invalid_action_and_ref() {
        let req = get_req("/api/containers/api/actions/rm")
            .method("POST")
            .body(Body::empty())
            .unwrap();
        assert_eq!(call(req).await.0, StatusCode::BAD_REQUEST);

        let req = get_req("/api/containers/..%2Fetc")
            .body(Body::empty())
            .unwrap();
        assert_eq!(call(req).await.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn metrics_not_ready_then_ready() {
        let st = test_state();
        let app = router(st.clone());
        let resp = app
            .clone()
            .oneshot(get_req("/api/metrics/live").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);

        st.metrics.set_latest(metrics::Sampler::new().sample());
        let resp = app
            .oneshot(get_req("/api/metrics/live").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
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
}
