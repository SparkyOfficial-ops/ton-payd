use std::str::FromStr;

use tonpay_domain::{
    Asset, AssetWhitelist, BatchState, CreatePayoutInput, DomainError, JettonConfig, NanoAmount,
    QueryId23, QueryIdSlot, SlotState, TonAddress,
};

#[test]
fn nano_amount_exact_decimal_roundtrip() {
    let a = NanoAmount::parse_decimal("12.3456789", 9).unwrap();
    assert_eq!(a.as_u128(), 12_345_678_900);
    assert_eq!(a.format_decimal(9), "12.3456789");

    let usdt = NanoAmount::parse_decimal("100.5", 6).unwrap();
    assert_eq!(usdt.as_u128(), 100_500_000);
    assert_eq!(usdt.format_decimal(6), "100.5");

    assert!(NanoAmount::parse_decimal("-1.0", 9).is_err());
    assert!(NanoAmount::parse_decimal("1.0000000001", 9).is_err());
}

#[test]
fn nano_amount_json_serializes_as_string() {
    let amt = NanoAmount::new(123_456_789_012_345_678_901);
    let json = serde_json::to_string(&amt).unwrap();
    assert_eq!(json, "\"123456789012345678901\"");
    let parsed: NanoAmount = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, amt);
}

#[test]
fn ton_address_raw_and_user_friendly_roundtrip() {
    let mut hash = [0u8; 32];
    for (i, b) in hash.iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(7).wrapping_add(3);
    }
    let addr = TonAddress::new(0, hash);
    let bounceable = addr.to_bounceable();
    let non_bounceable = addr.to_non_bounceable();
    let raw = addr.to_raw();

    assert!(bounceable.starts_with("EQ"));
    assert!(non_bounceable.starts_with("UQ"));
    assert_eq!(TonAddress::parse(&bounceable).unwrap(), addr);
    assert_eq!(TonAddress::parse(&non_bounceable).unwrap(), addr);
    assert_eq!(TonAddress::parse(&raw).unwrap(), addr);

    // Masterchain (-1)
    let mc = TonAddress::new(-1, [0xab; 32]);
    let mc_uf = mc.to_bounceable();
    assert_eq!(TonAddress::parse(&mc_uf).unwrap(), mc);

    // Corrupted checksum must fail
    let mut bad = bounceable.into_bytes();
    bad[47] = if bad[47] == b'A' { b'B' } else { b'A' };
    let bad_str = String::from_utf8(bad).unwrap();
    assert!(matches!(
        TonAddress::parse(&bad_str),
        Err(DomainError::InvalidAddress(_))
    ));
}

#[test]
fn query_id_23_forbids_bit_1023_and_wraps_cleanly() {
    assert!(QueryId23::new(0, 1023).is_err());
    assert!(QueryId23::new(8192, 0).is_err());
    assert!(QueryId23::from_raw((10 << 10) | 1023).is_err());

    let last_in_shift = QueryId23::new(0, 1022).unwrap();
    let next = last_in_shift.next();
    assert_eq!(next.shift(), 1);
    assert_eq!(next.bit_number(), 0);

    let max_slot = QueryId23::new(8191, 1022).unwrap();
    let wrapped = max_slot.next();
    assert_eq!(wrapped.shift(), 0);
    assert_eq!(wrapped.bit_number(), 0);

    let decoded = QueryId23::from_raw(max_slot.to_raw()).unwrap();
    assert_eq!(decoded, max_slot);
}

#[test]
fn batch_state_machine_enforces_double_spend_invariants() {
    assert!(BatchState::Packing.can_transition_to(BatchState::Signed));
    assert!(BatchState::Signed.can_transition_to(BatchState::Sending));
    assert!(BatchState::Sending.can_transition_to(BatchState::Sent));
    assert!(BatchState::Sent.can_transition_to(BatchState::ExpiredChecking));
    assert!(BatchState::ExpiredChecking.can_transition_to(BatchState::ExpiredSafeToRepack));
    assert!(BatchState::ExpiredChecking.can_transition_to(BatchState::ManualReview));

    // Critical invariant: NEVER jump straight from Sending or Sent to ExpiredSafeToRepack without checking!
    assert!(!BatchState::Sending.can_transition_to(BatchState::ExpiredSafeToRepack));
    assert!(!BatchState::Sent.can_transition_to(BatchState::ExpiredSafeToRepack));
    assert!(!BatchState::Confirmed.can_transition_to(BatchState::ExpiredSafeToRepack));
}

#[test]
fn asset_whitelist_rejects_unlisted_jettons() {
    let usdt_master = TonAddress::new(0, [0x11; 32]);
    let fake_master = TonAddress::new(0, [0x22; 32]);
    let wl = AssetWhitelist::new(vec![JettonConfig {
        symbol: "USDT".into(),
        master: usdt_master,
        decimals: 6,
    }]);

    assert_eq!(wl.resolve("TON").unwrap(), Asset::Ton);
    assert_eq!(wl.resolve("usdt").unwrap(), Asset::jetton(usdt_master));
    assert_eq!(
        wl.resolve(&usdt_master.to_raw()).unwrap(),
        Asset::jetton(usdt_master)
    );
    assert!(matches!(
        wl.resolve(&fake_master.to_raw()),
        Err(DomainError::AssetNotWhitelisted(_))
    ));
    assert_eq!(Asset::from_str("TON").unwrap(), Asset::Ton);
}

#[test]
fn payout_fingerprint_detects_parameter_mismatch() {
    let base = CreatePayoutInput {
        idempotency_key: "pay-1".into(),
        recipient: TonAddress::new(0, [0x44; 32]),
        asset: Asset::Ton,
        amount: NanoAmount::ONE_TON,
        comment: Some("bonus".into()),
        bounce: Some(false),
        attach_ton: None,
        forward_ton_amount: None,
        webhook_url: None,
    };
    let mut changed = base.clone();
    changed.amount = NanoAmount::new(2_000_000_000);
    assert_ne!(base.fingerprint(), changed.fingerprint());
}

#[test]
fn slot_cooldown_blocks_premature_reuse() {
    let slot = QueryIdSlot {
        wallet_address: TonAddress::zero(0),
        query_id: QueryId23::new(0, 1).unwrap(),
        batch_id: None,
        state: SlotState::Released,
        available_after_unix: 1000,
    };
    assert!(!slot.is_reusable_at(999));
    assert!(slot.is_reusable_at(1000));
    assert!(slot.is_reusable_at(1500));
}
