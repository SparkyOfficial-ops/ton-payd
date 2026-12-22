import hashlib
import hmac
import time


def verify_tonpay_signature(
    secret: str,
    signature_header: str | None,
    raw_body: bytes,
    max_skew_sec: int = 300,
) -> bool:
    """Verify `X-TonPay-Signature: t=<ts>,v1=<hmac_sha256>` in constant time."""
    if not signature_header:
        return False

    parts: dict[str, str] = {}
    for segment in signature_header.split(","):
        if "=" in segment:
            k, v = segment.strip().split("=", 1)
            parts[k] = v

    if "t" not in parts or "v1" not in parts:
        return False

    try:
        ts = int(parts["t"])
    except ValueError:
        return False

    if abs(int(time.time()) - ts) > max_skew_sec:
        return False

    signed_payload = f"{ts}.".encode("utf-8") + raw_body
    expected = hmac.new(secret.encode("utf-8"), signed_payload, hashlib.sha256).hexdigest()
    return hmac.compare_digest(expected, parts["v1"])
