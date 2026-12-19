use std::process::Command;

use tempfile::tempdir;

#[test]
fn ton_payd_cli_init_and_validate_config_roundtrip() {
    let dir = tempdir().unwrap();
    let bin = env!("CARGO_BIN_EXE_ton-payd");

    let init_out = Command::new(bin)
        .args([
            "init",
            "--output-dir",
            dir.path().to_str().unwrap(),
            "--passphrase",
            "cli-test-passphrase-123",
        ])
        .output()
        .expect("failed to execute ton-payd init");
    assert!(
        init_out.status.success(),
        "ton-payd init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&init_out.stdout);
    assert!(stdout.contains("Highload v3 address (EQ):"));
    assert!(dir.path().join("wallet.keystore.json").exists());
    assert!(dir.path().join("ton-payd.toml").exists());

    let val_out = Command::new(bin)
        .args([
            "--config",
            dir.path().join("ton-payd.toml").to_str().unwrap(),
            "validate",
        ])
        .output()
        .expect("failed to execute ton-payd validate");
    assert!(
        val_out.status.success(),
        "ton-payd validate failed: {}",
        String::from_utf8_lossy(&val_out.stderr)
    );
    let val_stdout = String::from_utf8_lossy(&val_out.stdout);
    assert!(val_stdout.contains("Configuration valid:"));
}
