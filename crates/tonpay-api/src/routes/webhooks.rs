use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use tonpay_crypto::ApiScope;
use tonpay_webhook::replay_dlq;

use crate::auth::authorize_request;
use crate::dto::{ReplayWebhooksDto, ReplayWebhooksResponseDto, WebhookDlqDto};
use crate::state::AppState;
use crate::ApiError;

#[derive(Debug, Deserialize)]
pub struct DlqQuery {
    #[serde(default = "default_limit")]
    pub limit: u32,
}

fn default_limit() -> u32 {
    50
}

/// List webhooks currently sitting in the Dead Letter Queue (DLQ).
#[utoipa::path(
    get,
    path = "/api/v1/webhooks/dlq",
    responses((status = 200, description = "DLQ webhooks", body = [WebhookDlqDto])),
    security(("bearer_auth" = []))
)]
pub async fn list_dlq_webhooks(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<DlqQuery>,
) -> Result<Json<Vec<WebhookDlqDto>>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::Admin)?;
    let items = state.store.list_dlq_webhooks(q.limit.min(200)).await?;
    Ok(Json(items.into_iter().map(Into::into).collect()))
}

/// Requeue failed DLQ webhooks for immediate redelivery.
#[utoipa::path(
    post,
    path = "/api/v1/webhooks/replay",
    request_body = ReplayWebhooksDto,
    responses((status = 200, description = "Replayed count", body = ReplayWebhooksResponseDto)),
    security(("bearer_auth" = []))
)]
pub async fn replay_webhooks(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ReplayWebhooksDto>,
) -> Result<Json<ReplayWebhooksResponseDto>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::Admin)?;
    let replayed = replay_dlq(state.store.as_ref(), req.ids.as_deref()).await?;
    Ok(Json(ReplayWebhooksResponseDto { replayed }))
}
