//! Embedded Preact UI (`ui/dist/`).

use axum::body::Body;
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../ui/dist"]
struct Assets;

fn asset_response(path: &str) -> Option<Response> {
    let file = Assets::get(path)?;
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    Some(
        (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime.as_ref().to_string()),
                (header::CACHE_CONTROL, cache.to_string()),
            ],
            Body::from(file.data.into_owned()),
        )
            .into_response(),
    )
}

pub async fn serve_asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.is_empty() {
        return asset_response("index.html")
            .unwrap_or_else(|| (StatusCode::NOT_FOUND, "UI chưa được build").into_response());
    }
    if let Some(resp) = asset_response(path) {
        return resp;
    }
    // SPA fallback for client routes (never mask missing /api/* or static files).
    if !path.starts_with("api/") && !path.contains('.') {
        if let Some(resp) = asset_response("index.html") {
            return resp;
        }
    }
    (StatusCode::NOT_FOUND, "Không tìm thấy").into_response()
}
