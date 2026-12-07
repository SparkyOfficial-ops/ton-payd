use std::sync::Arc;

use chrono::{DateTime, Utc};
use tonpay_domain::Invoice;
use tonpay_store::Store;
use tracing::info;

use crate::PayInError;

/// Sweeps overdue `PENDING` and `PARTIAL` invoices into `EXPIRED` and emits `invoice.expired`
/// webhooks atomically through the Transactional Outbox.
pub struct InvoiceExpirySweeper {
    store: Arc<dyn Store>,
    default_webhook_url: Option<String>,
}

impl InvoiceExpirySweeper {
    pub fn new(store: Arc<dyn Store>, default_webhook_url: Option<String>) -> Self {
        Self {
            store,
            default_webhook_url,
        }
    }

    pub async fn sweep_at(&self, now: DateTime<Utc>) -> Result<Vec<Invoice>, PayInError> {
        let expired = self
            .store
            .expire_overdue_invoices(now, self.default_webhook_url.as_deref())
            .await?;
        if !expired.is_empty() {
            info!(count = expired.len(), "expired overdue invoices");
        }
        Ok(expired)
    }
}
