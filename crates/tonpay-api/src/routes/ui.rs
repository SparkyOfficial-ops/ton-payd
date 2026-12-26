use axum::extract::{Path, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};

use crate::assets::WebAssets;
use crate::state::AppState;

/// Serves the embedded Hosted Checkout page at `/pay/{invoice_id}`.
pub async fn hosted_pay_page(Path(_invoice_id): Path<String>) -> Response {
    match WebAssets::get("pay.html") {
        Some(file) => Html(String::from_utf8_lossy(&file.data).into_owned()).into_response(),
        None => (StatusCode::NOT_FOUND, "checkout page missing").into_response(),
    }
}

/// Serves the embedded Admin Operations Console at `/ui` when `enable_ui = true`.
pub async fn admin_ui_page(State(state): State<AppState>) -> Response {
    if !state.enable_ui {
        return (
            StatusCode::NOT_FOUND,
            "Admin UI disabled (start with --enable-ui or ui.enabled = true)",
        )
            .into_response();
    }
    match WebAssets::get("admin.html") {
        Some(file) => Html(String::from_utf8_lossy(&file.data).into_owned()).into_response(),
        None => (StatusCode::NOT_FOUND, "admin console missing").into_response(),
    }
}

/// Serves embedded static assets (`styles.css`, `checkout.js`, `admin.js`, `favicon.svg`).
pub async fn embedded_asset(Path(path): Path<String>) -> Response {
    let clean = path.trim_start_matches('/');
    match WebAssets::get(clean) {
        Some(file) => {
            let mime = mime_guess::from_path(clean).first_or_octet_stream();
            (
                [(CONTENT_TYPE, mime.as_ref().to_string())],
                file.data.into_owned(),
            )
                .into_response()
        }
        None => (StatusCode::NOT_FOUND, "asset not found").into_response(),
    }
}
