use std::sync::Arc;

use chrono::{Duration, Utc};
use tonpay_domain::{
    AssetWhitelist, CreateInvoiceInput, Invoice, InvoicePaymentPayload, InvoiceStatus,
};
use tonpay_store::Store;
use tonpay_ton::{build_ton_deeplink, build_tonconnect_payload, render_qr_svg};
use ulid::Ulid;

use crate::config::PayInConfig;
use crate::memo::generate_text_memo;
use crate::PayInError;

/// Non-custodial invoice management service.
pub struct InvoiceService {
    config: PayInConfig,
    whitelist: AssetWhitelist,
    store: Arc<dyn Store>,
}

impl InvoiceService {
    pub fn new(config: PayInConfig, store: Arc<dyn Store>) -> Self {
        let whitelist = config.asset_whitelist();
        Self {
            config,
            whitelist,
            store,
        }
    }

    pub fn config(&self) -> &PayInConfig {
        &self.config
    }

    pub fn whitelist(&self) -> &AssetWhitelist {
        &self.whitelist
    }

    /// Creates an invoice idempotently by `external_id`, returning full payment instructions
    /// (`pay_address`, `comment`, `ton://` deeplink, TonConnect JSON payload, SVG QR, and hosted checkout URL).
    pub async fn create_invoice(
        &self,
        input: CreateInvoiceInput,
    ) -> Result<(InvoicePaymentPayload, bool), PayInError> {
        if input.external_id.trim().is_empty() {
            return Err(PayInError::InvalidRequest(
                "external_id must not be empty".into(),
            ));
        }
        if input.amount.is_zero() {
            return Err(PayInError::InvalidRequest(
                "invoice amount must be greater than zero".into(),
            ));
        }
        self.whitelist.validate(&input.asset)?;

        let ttl = if input.ttl_sec == 0 {
            self.config.default_ttl_sec
        } else {
            input.ttl_sec
        };
        let now = Utc::now();
        let invoice = Invoice {
            id: format!("inv_{}", Ulid::new()),
            external_id: input.external_id,
            merchant_address: self.config.merchant_address,
            asset: input.asset,
            expected_amount: input.amount,
            received_amount: tonpay_domain::NanoAmount::ZERO,
            memo: generate_text_memo(&self.config.memo_prefix),
            status: InvoiceStatus::Pending,
            expires_at: now + Duration::seconds(ttl as i64),
            metadata: input.metadata,
            webhook_url: input.webhook_url,
            created_at: now,
            updated_at: now,
        };

        let (stored, created) = self.store.create_invoice_idempotent(&invoice).await?;
        let payload = self.build_payment_payload(stored)?;
        Ok((payload, created))
    }

    pub async fn get_invoice_payload(
        &self,
        invoice_id: &str,
    ) -> Result<Option<InvoicePaymentPayload>, PayInError> {
        let Some(inv) = self.store.get_invoice(invoice_id).await? else {
            return Ok(None);
        };
        Ok(Some(self.build_payment_payload(inv)?))
    }

    pub fn build_payment_payload(
        &self,
        invoice: Invoice,
    ) -> Result<InvoicePaymentPayload, PayInError> {
        let pay_address = invoice.merchant_address.to_non_bounceable();
        let comment = invoice.memo.clone();
        let ton_deeplink = build_ton_deeplink(
            &invoice.merchant_address,
            &invoice.asset,
            invoice.remaining_amount().max(invoice.expected_amount),
            &comment,
        );
        let tonconnect_payload = build_tonconnect_payload(
            &invoice.merchant_address,
            &invoice.asset,
            invoice.expected_amount,
            &comment,
            invoice.expires_at.timestamp(),
        )?;
        let qr_svg = render_qr_svg(&ton_deeplink)?;
        let hosted_url = format!(
            "{}/pay/{}",
            self.config.public_base_url.trim_end_matches('/'),
            invoice.id
        );

        Ok(InvoicePaymentPayload {
            invoice,
            pay_address,
            comment,
            ton_deeplink,
            tonconnect_payload,
            qr_svg,
            hosted_url,
        })
    }
}
