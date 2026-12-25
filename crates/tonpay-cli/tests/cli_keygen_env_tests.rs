use std::process::Command;

use tempfile::tempdir;

#[test]
fn cli_keygen_creates_encrypted_keystore_and_env_overrides_config() {
    let dir = tempdir().unwrap();
    let bin = env!("CARGO_BIN_EXE_ton-payd");
    let ks_path = dir.path().join("hlv3.keystore.json");

    let out = Command::new(bin)
        .args([
            "keygen",
            "--output",
            ks_path.to_str().unwrap(),
            "--passphrase",
            "pass-xyz-123",
            "--subwallet-id",
            "4269",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "keygen failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(ks_path.exists());

    // Second run without overwrite must fail safely
    let out2 = Command::new(bin)
        .args([
            "keygen",
            "--output",
            ks_path.to_str().unwrap(),
            "--passphrase",
            "pass-xyz-123",
        ])
        .output()
        .unwrap();
    assert!(!out2.status.success());

    // Validate default config with TONPAY_DATABASE__URL env override
    let val = Command::new(bin)
        .env("TONPAY_DATABASE__URL", "sqlite::memory:")
        .args([
            "--config",
            dir.path().join("nonexistent.toml").to_str().unwrap(),
            "validate",
        ])
        .output()
        .unwrap();
    assert!(val.status.success());
    let stdout = String::from_utf8_lossy(&val.stdout);
    assert!(stdout.contains("sqlite::memory:"));
}
