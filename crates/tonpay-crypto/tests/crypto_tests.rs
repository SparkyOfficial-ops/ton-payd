use tempfile::tempdir;
use tonpay_crypto::{
    sign_webhook_payload, verify_ed25519_hash, verify_webhook_signature, ApiScope,
    EncryptedKeystore, HashedApiKey, InMemorySigner, KdfParams, PayoutSigner,
};

#[tokio::test]
async fn encrypted_keystore_roundtrip_and_wrong_password_rejection() {
    let signer = InMemorySigner::generate();
    let pk = signer.public_key().await.unwrap();

    let ks = EncryptedKeystore::encrypt_signer(
        &signer,
        "correct-horse-battery-staple",
        KdfParams::fast_for_tests(),
    )
    .unwrap();

    let dir = tempdir().unwrap();
    let path = dir.path().join("wallet.keystore.json");
    ks.save_to_path(&path).unwrap();

    let loaded = EncryptedKeystore::load_from_path(&path).unwrap();
    assert!(loaded.decrypt_signer("wrong-password").is_err());

    let restored = loaded
        .decrypt_signer("correct-horse-battery-staple")
        .unwrap();
    assert_eq!(restored.public_key().await.unwrap(), pk);

    let msg_hash = [0x42u8; 32];
    let sig = restored.sign_hash(&msg_hash).await.unwrap();
    verify_ed25519_hash(&pk, &msg_hash, &sig).unwrap();
}

#[test]
fn webhook_hmac_signature_verifies_and_rejects_tampering_or_replay() {
    let secret = "whsec_test_123456";
    let body = br#"{"event":"invoice.paid","amount":"1000000000"}"#;
    let ts = 1_780_000_000;

    let header = sign_webhook_payload(secret, ts, body);
    assert!(header.starts_with("t=1780000000,v1="));

    verify_webhook_signature(secret, &header, body, ts + 30, 300).unwrap();
    assert!(verify_webhook_signature(secret, &header, b"tampered", ts + 30, 300).is_err());
    assert!(verify_webhook_signature("wrong-secret", &header, body, ts + 30, 300).is_err());
    assert!(verify_webhook_signature(secret, &header, body, ts + 600, 300).is_err());
}

#[test]
fn api_key_scopes_enforce_least_privilege() {
    let inv_key =
        HashedApiKey::from_plaintext("merchant", "sk_live_inv_123", vec![ApiScope::InvoicesAll]);
    assert!(inv_key.matches_token("sk_live_inv_123"));
    assert!(!inv_key.matches_token("sk_live_inv_124"));
    assert!(inv_key.has_scope(&ApiScope::InvoicesRead));
    assert!(inv_key.has_scope(&ApiScope::InvoicesWrite));
    assert!(!inv_key.has_scope(&ApiScope::PayoutsWrite));
    assert!(!inv_key.has_scope(&ApiScope::Admin));

    let admin_key = HashedApiKey::from_plaintext("ops", "sk_live_admin_999", vec![ApiScope::Admin]);
    assert!(admin_key.has_scope(&ApiScope::PayoutsWrite));
    assert!(admin_key.has_scope(&ApiScope::InvoicesWrite));
    assert!(admin_key.has_scope(&ApiScope::Admin));
}
