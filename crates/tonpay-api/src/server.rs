use axum::routing::{get, post};
use axum::Router;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::openapi::ApiDoc;
use crate::routes::{batches, health, invoices, payouts, status, ui, webhooks};
use crate::state::AppState;

/// Assembles the complete Axum router with REST v1 API, Swagger UI (`/docs`), Prometheus `/metrics`,
/// Hosted Checkout (`/pay/{id}`), and embedded Operations Console (`/ui`).
pub fn build_router(state: AppState) -> Router {
    Router::new()
        // Health & Prometheus
        .route("/healthz", get(health::healthz))
        .route("/readyz", get(health::readyz))
        .route("/metrics", get(health::prometheus_metrics))
        // Hosted Checkout & Embedded Admin UI
        .route("/pay/{invoice_id}", get(ui::hosted_pay_page))
        .route("/ui", get(ui::admin_ui_page))
        .route("/ui/assets/{*path}", get(ui::embedded_asset))
        .route(
            "/api/v1/public/invoices/{id}",
            get(invoices::get_public_invoice),
        )
        // Pay-In Invoices API
        .route(
            "/api/v1/invoices",
            post(invoices::create_invoice).get(invoices::list_invoices),
        )
        .route("/api/v1/invoices/{id}", get(invoices::get_invoice))
        .route(
            "/api/v1/invoices/{id}/qr.svg",
            get(invoices::get_invoice_qr),
        )
        // Pay-Out Queue & Approvals API
        .route(
            "/api/v1/payouts",
            post(payouts::create_payout).get(payouts::list_payouts),
        )
        .route("/api/v1/payouts/{id}", get(payouts::get_payout))
        .route(
            "/api/v1/payouts/{id}/approve",
            post(payouts::approve_payout),
        )
        .route("/api/v1/payouts/{id}/reject", post(payouts::reject_payout))
        // Highload v3 Batches & Manual Review API
        .route("/api/v1/batches", get(batches::list_batches))
        .route("/api/v1/batches/drain", post(batches::drain_batches))
        .route("/api/v1/batches/{id}", get(batches::inspect_batch))
        .route("/api/v1/batches/{id}/resolve", post(batches::resolve_batch))
        // Webhook Outbox DLQ API
        .route("/api/v1/webhooks/dlq", get(webhooks::list_dlq_webhooks))
        .route("/api/v1/webhooks/replay", post(webhooks::replay_webhooks))
        // Daemon Status
        .route("/api/v1/status", get(status::get_status))
        // Auto-generated OpenAPI 3.1 Swagger UI
        .merge(SwaggerUi::new("/docs").url("/api-docs/openapi.json", ApiDoc::openapi()))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
