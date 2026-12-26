use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use crate::state::AppState;

pub async fn healthz() -> impl IntoResponse {
    Json(json!({ "status": "ok", "service": "ton-payd" }))
}

pub async fn readyz(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({
        "ready": true,
        "store": state.store.backend_name(),
        "transport": state.transport.provider_name(),
        "payin": state.invoice_service.is_some(),
        "payout": state.payout_engine.is_some(),
    }))
}

pub async fn prometheus_metrics(State(state): State<AppState>) -> impl IntoResponse {
    let body = state.prometheus.render();
    (
        [(CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
        body,
    )
}
