use std::sync::Arc;

use chrono::Utc;
use serde_json::json;
use tonpay_domain::{
    IncomingTx, InvoiceStatus, WebhookEventType, WebhookOutboxItem, WebhookStatus,
};
use tonpay_store::{InvoicePaymentUpdate, Store};
use tracing::{info, warn};
use ulid::Ulid;

use crate::config::PayInConfig;
use crate::parser::ParsedPayment;
use crate::PayInError;

/// Result of reconciling a verified incoming payment against persisted invoices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchResult {
    DuplicateIgnored,
    UnmatchedRecorded,
    InvoiceUpdated {
        invoice_id: String,
        new_status: InvoiceStatus,
    },
}

/// Reconciles verified payments against active invoices and atomically commits
/// `(incoming_txs, invoices, webhook_outbox)` in a single SQL transaction.
pub struct InvoiceMatcher {
    config: PayInConfig,
    store: Arc<dyn Store>,
}

impl InvoiceMatcher {
    pub fn new(config: PayInConfig, store: Arc<dyn Store>) -> Self {
        Self { config, store }
    }

    pub async fn apply_payment(&self, payment: &ParsedPayment) -> Result<MatchResult, PayInError> {
        let now = Utc::now();
        let matched_invoice = match &payment.memo {
            Some(memo) => self.store.get_invoice_by_memo(memo).await?,
            None => None,
        };

        let mut invoice_update: Option<InvoicePaymentUpdate> = None;
        let mut webhook: Option<WebhookOutboxItem> = None;
        let mut matched_id: Option<String> = None;

        if let Some(inv) = matched_invoice {
            matched_id = Some(inv.id.clone());

            if inv.asset != payment.asset {
                warn!(
                    invoice_id = %inv.id,
                    expected_asset = %inv.asset,
                    received_asset = %payment.asset,
                    "incoming payment asset does not match invoice asset; recording without crediting"
                );
            } else if inv.status.is_terminal() {
                warn!(
                    invoice_id = %inv.id,
                    status = %inv.status,
                    tx_hash = %payment.tx_hash,
                    "received late payment for terminal invoice; recording tx for audit"
                );
            } else if now > inv.expires_at {
                warn!(
                    invoice_id = %inv.id,
                    tx_hash = %payment.tx_hash,
                    "received payment past invoice TTL; ignoring credit"
                );
            } else {
                let new_received = inv.received_amount.checked_add(payment.amount)?;
                let tolerance = inv
                    .expected_amount
                    .bps_tolerance(self.config.amount_tolerance_bps)?;
                let new_status = inv.evaluate_status(new_received, tolerance);

                invoice_update = Some(InvoicePaymentUpdate {
                    invoice_id: inv.id.clone(),
                    new_received_amount: new_received,
                    new_status,
                    updated_at: now,
                });

                let event_type = match new_status {
                    InvoiceStatus::Partial => Some(WebhookEventType::InvoicePartial),
                    InvoiceStatus::Paid => Some(WebhookEventType::InvoicePaid),
                    InvoiceStatus::Overpaid => Some(WebhookEventType::InvoiceOverpaid),
                    _ => None,
                };

                if let (Some(evt), Some(target_url)) = (
                    event_type,
                    inv.webhook_url
                        .as_deref()
                        .or(self.config.default_webhook_url.as_deref()),
                ) {
                    webhook = Some(WebhookOutboxItem {
                        id: format!("wh_{}", Ulid::new()),
                        event_type: evt,
                        payload_json: json!({
                            "event": evt.as_str(),
                            "invoice_id": inv.id,
                            "external_id": inv.external_id,
                            "asset": inv.asset.canonical_id(),
                            "expected_amount": inv.expected_amount,
                            "received_amount": new_received,
                            "tx_hash": payment.tx_hash,
                            "msg_hash": payment.msg_hash,
                            "status": new_status.as_str(),
                            "metadata": inv.metadata,
                        }),
                        target_url: target_url.to_string(),
                        attempts: 0,
                        next_retry_at: now,
                        last_error: None,
                        status: WebhookStatus::Pending,
                        created_at: now,
                        updated_at: now,
                    });
                }
            }
        }

        let incoming_record = IncomingTx {
            tx_hash: payment.tx_hash.clone(),
            msg_hash: payment.msg_hash.clone(),
            lt: payment.lt,
            source: payment.source,
            asset: payment.asset.clone(),
            amount: payment.amount,
            memo: payment.memo.clone(),
            invoice_id: matched_id,
            processed_at: now,
        };

        let inserted = self
            .store
            .record_incoming_payment_tx(
                &incoming_record,
                invoice_update.as_ref(),
                webhook.as_ref(),
            )
            .await?;

        if !inserted {
            return Ok(MatchResult::DuplicateIgnored);
        }

        if let Some(upd) = invoice_update {
            info!(
                invoice_id = %upd.invoice_id,
                new_status = %upd.new_status,
                received = %upd.new_received_amount,
                tx_hash = %payment.tx_hash,
                "invoice payment reconciled"
            );
            Ok(MatchResult::InvoiceUpdated {
                invoice_id: upd.invoice_id,
                new_status: upd.new_status,
            })
        } else {
            Ok(MatchResult::UnmatchedRecorded)
        }
    }
}
