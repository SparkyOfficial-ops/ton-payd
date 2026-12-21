import crypto from "node:crypto";

/**
 * Verifies the `X-TonPay-Signature: t=<unix_ts>,v1=<hmac_sha256>` header in constant time
 * with replay-window protection.
 */
export function verifyTonPayWebhook(
  secret: string,
  signatureHeader: string | undefined,
  rawBody: string | Buffer,
  maxSkewSec = 300
): boolean {
  if (!signatureHeader) return false;

  let tsStr: string | undefined;
  let v1Hex: string | undefined;
  for (const part of signatureHeader.split(",")) {
    const trimmed = part.trim();
    if (trimmed.startsWith("t=")) tsStr = trimmed.slice(2);
    if (trimmed.startsWith("v1=")) v1Hex = trimmed.slice(3);
  }
  if (!tsStr || !v1Hex) return false;

  const ts = Number(tsStr);
  const nowSec = Math.floor(Date.now() / 1000);
  if (!Number.isFinite(ts) || Math.abs(nowSec - ts) > maxSkewSec) {
    return false;
  }

  const bodyStr = Buffer.isBuffer(rawBody) ? rawBody.toString("utf8") : rawBody;
  const expectedHex = crypto
    .createHmac("sha256", secret)
    .update(`${ts}.${bodyStr}`)
    .digest("hex");

  const expectedBuf = Buffer.from(expectedHex, "utf8");
  const actualBuf = Buffer.from(v1Hex, "utf8");
  if (expectedBuf.length !== actualBuf.length) return false;
  return crypto.timingSafeEqual(expectedBuf, actualBuf);
}
