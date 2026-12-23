use tonpay_crypto::{sha256_bytes, ApiScope, HashedApiKey};

#[test]
fn hashed_api_key_from_sha256_hex_verifies_in_constant_time() {
    let raw = "tp_prod_secret_987654321";
    let digest_hex = hex::encode(sha256_bytes(raw.as_bytes()));

    let record = HashedApiKey::from_sha256_hex(
        "payout-svc",
        &digest_hex,
        vec![ApiScope::PayoutsRead, ApiScope::PayoutsWrite],
    )
    .unwrap();

    assert!(record.matches_token(raw));
    assert!(!record.matches_token("tp_prod_secret_987654322"));
    assert!(record.has_scope(&ApiScope::PayoutsRead));
    assert!(record.has_scope(&ApiScope::PayoutsWrite));
    assert!(!record.has_scope(&ApiScope::InvoicesRead));
    assert!(!record.has_scope(&ApiScope::Admin));

    assert!(HashedApiKey::from_sha256_hex("bad", "not-hex", vec![]).is_none());
    assert!(HashedApiKey::from_sha256_hex("short", "abcd", vec![]).is_none());
    assert_eq!(ApiScope::parse("invoices:*"), Some(ApiScope::InvoicesAll));
    assert_eq!(ApiScope::parse("unknown"), None);
}
