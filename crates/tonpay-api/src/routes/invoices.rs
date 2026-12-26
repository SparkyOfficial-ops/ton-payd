use std::str::FromStr;

use axum::extract::{Path, Query, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use tonpay_crypto::ApiScope;
use tonpay_domain::{CreateInvoiceInput, NanoAmount};

use crate::auth::authorize_request;
use crate::dto::{CreateInvoiceDto, InvoiceDto, InvoicePaymentResponseDto};
use crate::state::AppState;
use crate::ApiError;

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
}

fn default_limit() -> u32 {
    50
}

/// Create a non-custodial Pay-In invoice (idempotent by `external_id`).
#[utoipa::path(
    post,
    path = "/api/v1/invoices",
    request_body = CreateInvoiceDto,
    responses(
        (status = 201, description = "Invoice created", body = InvoicePaymentResponseDto),
        (status = 200, description = "Existing invoice returned idempotently", body = InvoicePaymentResponseDto),
        (status = 400, description = "Invalid parameters or non-whitelisted Jetton")
    ),
    security(("bearer_auth" = []))
)]
pub async fn create_invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateInvoiceDto>,
) -> Result<impl IntoResponse, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::InvoicesWrite)?;
    let svc = state
        .invoice_service
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-In module is not enabled"))?;

    let asset = svc.whitelist().resolve(&req.asset)?;
    let amount = NanoAmount::from_str(&req.amount)?;
    let (payload, created) = svc
        .create_invoice(CreateInvoiceInput {
            external_id: req.external_id,
            asset,
            amount,
            ttl_sec: req.ttl_sec,
            metadata: req.metadata,
            webhook_url: req.webhook_url,
        })
        .await?;

    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(InvoicePaymentResponseDto::from(payload))))
}

/// List recent Pay-In invoices.
#[utoipa::path(
    get,
    path = "/api/v1/invoices",
    responses((status = 200, description = "List of invoices", body = [InvoiceDto])),
    security(("bearer_auth" = []))
)]
pub async fn list_invoices(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Result<Json<Vec<InvoiceDto>>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::InvoicesRead)?;
    let list = state
        .store
        .list_invoices(q.limit.min(200), q.offset)
        .await?;
    Ok(Json(list.into_iter().map(Into::into).collect()))
}

/// Fetch invoice status and payment payload by ID.
#[utoipa::path(
    get,
    path = "/api/v1/invoices/{id}",
    params(("id" = String, Path, description = "Invoice ID")),
    responses(
        (status = 200, description = "Invoice details", body = InvoicePaymentResponseDto),
        (status = 404, description = "Invoice not found")
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_invoice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<InvoicePaymentResponseDto>, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::InvoicesRead)?;
    let svc = state
        .invoice_service
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-In module is not enabled"))?;
    let payload = svc
        .get_invoice_payload(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("invoice {id} not found")))?;
    Ok(Json(payload.into()))
}

/// Render crisp SVG QR code for an invoice's `ton://transfer/...` payment URI.
#[utoipa::path(
    get,
    path = "/api/v1/invoices/{id}/qr.svg",
    params(("id" = String, Path, description = "Invoice ID")),
    responses((status = 200, description = "SVG QR code", content_type = "image/svg+xml")),
    security(("bearer_auth" = []))
)]
pub async fn get_invoice_qr(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    authorize_request(&headers, &state.api_keys, &ApiScope::InvoicesRead)?;
    let svc = state
        .invoice_service
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-In module is not enabled"))?;
    let payload = svc
        .get_invoice_payload(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("invoice {id} not found")))?;
    Ok((
        [(CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
        payload.qr_svg,
    ))
}

/// Public read-only endpoint backing the Hosted Checkout page (`/pay/{id}`).
pub async fn get_public_invoice(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<InvoicePaymentResponseDto>, ApiError> {
    let svc = state
        .invoice_service
        .as_ref()
        .ok_or_else(|| ApiError::service_unavailable("Pay-In module is not enabled"))?;
    let payload = svc
        .get_invoice_payload(&id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("invoice {id} not found")))?;
    Ok(Json(payload.into()))
}
