use chrono::{Duration, Utc};
use serde_json::json;
use tonpay_domain::{Asset, DomainError, Invoice, InvoiceStatus, NanoAmount, TonAddress};

fn make_invoice(expected: u128) -> Invoice {
    let now = Utc::now();
    Invoice {
        id: "inv_edge".into(),
        external_id: "ext_edge".into(),
        merchant_address: TonAddress::zero(0),
        asset: Asset::Ton,
        expected_amount: NanoAmount::new(expected),
        received_amount: NanoAmount::ZERO,
        memo: "tp_edge".into(),
        status: InvoiceStatus::Pending,
        expires_at: now + Duration::minutes(30),
        metadata: json!({}),
        webhook_url: None,
        created_at: now,
        updated_at: now,
    }
}

#[test]
fn invoice_status_tolerance_boundaries_are_exact_integers() {
    let inv = make_invoice(10_000_000_000); // 10 TON
    let tol = inv.expected_amount.bps_tolerance(50).unwrap(); // 0.5% = 0.05 TON
    assert_eq!(tol.as_u128(), 50_000_000);

    assert_eq!(
        inv.evaluate_status(NanoAmount::ZERO, tol),
        InvoiceStatus::Pending
    );
    assert_eq!(
        inv.evaluate_status(NanoAmount::new(9_949_999_999), tol),
        InvoiceStatus::Partial
    );
    assert_eq!(
        inv.evaluate_status(NanoAmount::new(9_950_000_000), tol),
        InvoiceStatus::Paid
    );
    assert_eq!(
        inv.evaluate_status(NanoAmount::new(10_000_000_000), tol),
        InvoiceStatus::Paid
    );
    assert_eq!(
        inv.evaluate_status(NanoAmount::new(10_050_000_000), tol),
        InvoiceStatus::Paid
    );
    assert_eq!(
        inv.evaluate_status(NanoAmount::new(10_050_000_001), tol),
        InvoiceStatus::Overpaid
    );
}

#[test]
fn nano_amount_arithmetic_catches_overflow_and_underflow() {
    let max = NanoAmount::new(u128::MAX);
    assert_eq!(
        max.checked_add(NanoAmount::new(1)),
        Err(DomainError::AmountOverflow)
    );
    assert_eq!(
        NanoAmount::ZERO.checked_sub(NanoAmount::new(1)),
        Err(DomainError::AmountUnderflow)
    );
    assert_eq!(max.checked_mul(2), Err(DomainError::AmountOverflow));

    // Also accepts numeric JSON literal when deserializing
    let from_num: NanoAmount = serde_json::from_str("42000000").unwrap();
    assert_eq!(from_num.as_u128(), 42_000_000);
}
