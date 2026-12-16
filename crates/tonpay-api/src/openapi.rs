use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};

use crate::dto::{
    BatchDto, BatchInspectionDto, CreateInvoiceDto, CreatePayoutDto, DaemonStatusDto,
    DrainResponseDto, InvoiceDto, InvoicePaymentResponseDto, PayoutDto, RejectPayoutDto,
    ReplayWebhooksDto, ReplayWebhooksResponseDto, ResolveBatchDto, WebhookDlqDto,
};
use crate::error::ApiErrorBody;
use crate::routes::{batches, invoices, payouts, status, webhooks};

struct BearerSecurityAddon;

impl Modify for BearerSecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearer_auth",
                SecurityScheme::Http(
                    HttpBuilder::new()
                        .scheme(HttpAuthScheme::Bearer)
                        .bearer_format("API Key")
                        .build(),
                ),
            );
        }
    }
}

/// Auto-generated OpenAPI 3.1 specification mounted at `/docs` via Swagger UI.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "ton-payd API",
        version = "0.3.0",
        description = "Self-hosted non-custodial TON Pay-In & Highload Wallet v3 Pay-Out Guard REST API"
    ),
    paths(
        invoices::create_invoice,
        invoices::list_invoices,
        invoices::get_invoice,
        invoices::get_invoice_qr,
        payouts::create_payout,
        payouts::list_payouts,
        payouts::get_payout,
        payouts::approve_payout,
        payouts::reject_payout,
        batches::list_batches,
        batches::inspect_batch,
        batches::resolve_batch,
        batches::drain_batches,
        webhooks::list_dlq_webhooks,
        webhooks::replay_webhooks,
        status::get_status,
    ),
    components(schemas(
        ApiErrorBody,
        CreateInvoiceDto,
        InvoiceDto,
        InvoicePaymentResponseDto,
        CreatePayoutDto,
        PayoutDto,
        RejectPayoutDto,
        BatchDto,
        BatchInspectionDto,
        ResolveBatchDto,
        DrainResponseDto,
        WebhookDlqDto,
        ReplayWebhooksDto,
        ReplayWebhooksResponseDto,
        DaemonStatusDto,
    )),
    modifiers(&BearerSecurityAddon)
)]
pub struct ApiDoc;
