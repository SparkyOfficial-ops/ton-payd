use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::CryptoError;

type HmacSha256 = Hmac<Sha256>;

pub const SIGNATURE_HEADER: &str = "X-TonPay-Signature";

/// Builds `X-TonPay-Signature: t=<ts>,v1=<hmac_sha256>` over `<ts>.<body>`.
pub fn sign_webhook_payload(secret: &str, timestamp_unix: i64, body: &[u8]) -> String {
    let mac_hex = compute_hmac_hex(secret.as_bytes(), timestamp_unix, body);
    format!("t={timestamp_unix},v1={mac_hex}")
}

/// Verifies `X-TonPay-Signature` using constant-time comparison and timestamp replay protection.
pub fn verify_webhook_signature(
    secret: &str,
    header_value: &str,
    body: &[u8],
    now_unix: i64,
    max_skew_sec: i64,
) -> Result<(), CryptoError> {
    let mut ts: Option<i64> = None;
    let mut v1: Option<&str> = None;

    for part in header_value.split(',') {
        let part = part.trim();
        if let Some(val) = part.strip_prefix("t=") {
            ts = val.parse::<i64>().ok();
        } else if let Some(val) = part.strip_prefix("v1=") {
            v1 = Some(val);
        }
    }

    let ts = ts.ok_or_else(|| CryptoError::InvalidSignature("missing t= timestamp".into()))?;
    let v1 = v1.ok_or_else(|| CryptoError::InvalidSignature("missing v1= signature".into()))?;

    if (now_unix - ts).abs() > max_skew_sec {
        return Err(CryptoError::InvalidSignature(format!(
            "timestamp skew exceeded: ts={ts}, now={now_unix}, max_skew={max_skew_sec}"
        )));
    }

    let expected_hex = compute_hmac_hex(secret.as_bytes(), ts, body);
    let expected_bytes = expected_hex.as_bytes();
    let actual_bytes = v1.as_bytes();

    if expected_bytes.len() != actual_bytes.len()
        || !bool::from(expected_bytes.ct_eq(actual_bytes))
    {
        return Err(CryptoError::InvalidSignature("HMAC mismatch".into()));
    }

    Ok(())
}

fn compute_hmac_hex(secret: &[u8], timestamp_unix: i64, body: &[u8]) -> String {
    let mut mac =
        HmacSha256::new_from_slice(secret).expect("HMAC-SHA256 accepts keys of any length");
    mac.update(timestamp_unix.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}
