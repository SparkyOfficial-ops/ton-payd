use std::str::FromStr;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use tonpay_crypto::ApiScope;
use tonpay_domain::BatchState;

use crate::auth::authorize_request;
use crate::dto::{BatchDto, BatchInspectionDto, DrainResponseDto, ResolveBatchDto};
use crate::state::AppState;
use crate::ApiError;

#[derive(Debug, Deserialize)]
pub struct BatchListQuery {
    pub state: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
}

fn default_limit() -> u32 {
    50
}

/// List Highload Wallet v3 payout batches.
#[utoipa::path(
    get,
    path = "/api/v1/batches",
    responses((status = 200, description = "List of batches", body = [BatchDto])),
    security(("bearer_auth" = []))
)]
pub async fn list_batches(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<BatchListQuery>,
) -> Result<Json<Vec<BatchDto>>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::PayoutsRead)?;
    let st = q
        .state
        .as_deref()
        .map(BatchState::from_str)
        .transpose()?;
    let batches = state
        .store
        .list_batches(st, q.limit.min(200), q.offset)
        .await?;
    Ok(Json(batches.into_iter().map(Into::into).collect()))
}

/// Inspect a payout batch along with its items and live on-chain `is_processed(query_id)` check.
#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}",
    params(("id" = String, Path, description = "Batch ID")),
    responses((status = 200, description = "Batch inspection", body = BatchInspectionDto)),
    security(("bearer_auth" = []))
)]
pub async fn inspect_batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<BatchInspectionDto>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::PayoutsRead)?;
    if let Some(engine) = &state.payout_engine {
        let info = engine.inspect_batch(&id).await?;
        return Ok(Json(info.into()));
    }
    let batch = state
        .store
        .get_batch(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("batch {id} not found")))?;
    let items = state.store.list_payouts_by_batch(&id).await?;
    Ok(Json(BatchInspectionDto {
        batch: batch.into(),
        items: items.into_iter().map(Into::into).collect(),
        on_chain_processed: None,
    }))
}

/// Resolve a `MANUAL_REVIEW` batch (`mark_confirmed`, `safe_repack`, or `mark_failed`).
#[utoipa::path(
    post,
    path = "/api/v1/batches/{id}/resolve",
    params(("id" = String, Path, description = "Batch ID")),
    request_body = ResolveBatchDto,
    responses((status = 200, description = "Batch resolved", body = BatchDto)),
    security(("bearer_auth" = []))
)]
pub async fn resolve_batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<ResolveBatchDto>,
) -> Result<Json<BatchDto>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::Admin)?;
    let engine = state
        .payout_engine
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-Out engine is not enabled"))?;
    let resolution = req.parse_resolution().ok_or_else(|| {
        ApiError::bad_request(
            "invalid resolution: expected 'mark_confirmed', 'safe_repack', or 'mark_failed'",
        )
    })?;
    let updated = engine.resolve_manual_review(&id, resolution, &req.note).await?;
    Ok(Json(updated.into()))
}

/// Trigger an immediate graceful drain flushing queued payouts and polling active batches.
#[utoipa::path(
    post,
    path = "/api/v1/batches/drain",
    responses((status = 200, description = "Drain completed", body = DrainResponseDto)),
    security(("bearer_auth" = []))
)]
pub async fn drain_batches(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<DrainResponseDto>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::Admin)?;
    let engine = state
        .payout_engine
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-Out engine is not enabled"))?;
    let flushed_batches = engine.drain(Duration::from_secs(15)).await?;
    Ok(Json(DrainResponseDto { flushed_batches }))
}
