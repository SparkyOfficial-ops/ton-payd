use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use chrono::Utc;
use tonpay_crypto::ApiScope;
use tonpay_domain::BatchState;

use crate::auth::authorize_any_scope;
use crate::dto::{format_batch_counts, DaemonStatusDto};
use crate::state::AppState;
use crate::ApiError;

/// Returns live daemon health: wallet TON balance, 23-bit slot utilization, MANUAL_REVIEW count,
/// and Webhook DLQ backlog.
#[utoipa::path(
    get,
    path = "/api/v1/status",
    responses((status = 200, description = "Daemon status", body = DaemonStatusDto)),
    security(("bearer_auth" = []))
)]
pub async fn get_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<DaemonStatusDto>, ApiError> {
    authorize_any_scope(
        &headers,
        &state.api_keys,
        &[
            ApiScope::Admin,
            ApiScope::InvoicesRead,
            ApiScope::PayoutsRead,
        ],
    )?;

    let batch_counts_raw = state.store.count_batches_by_state().await?;
    let manual_review_batches = batch_counts_raw
        .iter()
        .find(|(st, _)| *st == BatchState::ManualReview)
        .map(|(_, c)| *c)
        .unwrap_or(0);
    let webhook_dlq_count = state.store.count_dlq_webhooks().await?;

    let merchant_address = state
        .invoice_service
        .as_ref()
        .map(|s| s.config().merchant_address.to_non_bounceable());

    let mut payout_wallet_address = None;
    let mut wallet_balance_nano = None;
    let mut slot_utilization_ratio = None;

    if let Some(engine) = &state.payout_engine {
        let addr = engine.config().wallet_address;
        payout_wallet_address = Some(addr.to_bounceable());
        if let Ok(acc) = state.transport.get_account_state(&addr).await {
            wallet_balance_nano = Some(acc.balance.as_u128().to_string());
        }
        if let Ok(ratio) = engine
            .allocator()
            .utilization_ratio(Utc::now().timestamp())
            .await
        {
            slot_utilization_ratio = Some(ratio);
        }
    }

    Ok(Json(DaemonStatusDto {
        store_backend: state.store.backend_name().to_string(),
        transport_provider: state.transport.provider_name().to_string(),
        payin_enabled: state.invoice_service.is_some(),
        payout_enabled: state.payout_engine.is_some(),
        merchant_address,
        payout_wallet_address,
        wallet_balance_nano,
        slot_utilization_ratio,
        manual_review_batches,
        webhook_dlq_count,
        batch_counts: format_batch_counts(batch_counts_raw),
    }))
}
