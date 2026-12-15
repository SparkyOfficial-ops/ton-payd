use std::str::FromStr;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use tonpay_crypto::ApiScope;
use tonpay_domain::{Asset, CreatePayoutInput, NanoAmount, PayoutStatus, TonAddress};

use crate::auth::authorize_request;
use crate::dto::{CreatePayoutDto, PayoutDto, RejectPayoutDto};
use crate::state::AppState;
use crate::ApiError;

#[derive(Debug, Deserialize)]
pub struct PayoutListQuery {
    pub status: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
}

fn default_limit() -> u32 {
    50
}

/// Queue an idempotent TON or TEP-74 Jetton payout through the Highload Wallet v3 Guard.
#[utoipa::path(
    post,
    path = "/api/v1/payouts",
    request_body = CreatePayoutDto,
    responses(
        (status = 201, description = "Payout queued", body = PayoutDto),
        (status = 200, description = "Existing payout returned idempotently", body = PayoutDto),
        (status = 409, description = "Idempotency key conflict with different parameters"),
        (status = 422, description = "Rejected by PolicyGuard")
    ),
    security(("bearer_auth" = []))
)]
pub async fn create_payout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreatePayoutDto>,
) -> Result<impl IntoResponse, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::PayoutsWrite)?;
    let engine = state
        .payout_engine
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-Out engine is not enabled (zero-trust Pay-In-only mode)"))?;

    let recipient = TonAddress::parse(&req.recipient)?;
    let asset = Asset::from_str(&req.asset)?;
    let amount = NanoAmount::from_str(&req.amount)?;
    let attach_ton = req
        .attach_ton
        .as_deref()
        .map(NanoAmount::from_str)
        .transpose()?;
    let forward_ton_amount = req
        .forward_ton_amount
        .as_deref()
        .map(NanoAmount::from_str)
        .transpose()?;

    let (item, created) = engine
        .enqueue_payout(CreatePayoutInput {
            idempotency_key: req.idempotency_key,
            recipient,
            asset,
            amount,
            comment: req.comment,
            bounce: req.bounce,
            attach_ton,
            forward_ton_amount,
            webhook_url: req.webhook_url,
        })
        .await?;

    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(PayoutDto::from(item))))
}

/// List payouts with optional status filter.
#[utoipa::path(
    get,
    path = "/api/v1/payouts",
    responses((status = 200, description = "List of payouts", body = [PayoutDto])),
    security(("bearer_auth" = []))
)]
pub async fn list_payouts(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PayoutListQuery>,
) -> Result<Json<Vec<PayoutDto>>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::PayoutsRead)?;
    let status = q
        .status
        .as_deref()
        .map(PayoutStatus::from_str)
        .transpose()?;
    let items = state
        .store
        .list_payouts(status, q.limit.min(200), q.offset)
        .await?;
    Ok(Json(items.into_iter().map(Into::into).collect()))
}

/// Get a single payout by ID.
#[utoipa::path(
    get,
    path = "/api/v1/payouts/{id}",
    params(("id" = String, Path, description = "Payout ID")),
    responses(
        (status = 200, description = "Payout details", body = PayoutDto),
        (status = 404, description = "Payout not found")
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_payout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<PayoutDto>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::PayoutsRead)?;
    let item = state
        .store
        .get_payout(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("payout {id} not found")))?;
    Ok(Json(item.into()))
}

/// Approve a `PENDING_APPROVAL` payout so it enters the Highload v3 batch queue.
#[utoipa::path(
    post,
    path = "/api/v1/payouts/{id}/approve",
    params(("id" = String, Path, description = "Payout ID")),
    responses((status = 200, description = "Payout approved", body = PayoutDto)),
    security(("bearer_auth" = []))
)]
pub async fn approve_payout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<PayoutDto>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::Admin)?;
    let engine = state
        .payout_engine
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-Out engine is not enabled"))?;
    let updated = engine.approve_payout(&id).await?;
    Ok(Json(updated.into()))
}

/// Reject a `PENDING_APPROVAL` payout and emit a `payout.failed` webhook.
#[utoipa::path(
    post,
    path = "/api/v1/payouts/{id}/reject",
    params(("id" = String, Path, description = "Payout ID")),
    request_body = RejectPayoutDto,
    responses((status = 200, description = "Payout rejected", body = PayoutDto)),
    security(("bearer_auth" = []))
)]
pub async fn reject_payout(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<RejectPayoutDto>,
) -> Result<Json<PayoutDto>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::Admin)?;
    let engine = state
        .payout_engine
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-Out engine is not enabled"))?;
    let updated = engine.reject_payout(&id, &req.reason).await?;
    Ok(Json(updated.into()))
}
