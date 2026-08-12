use serde_json::{json, Value};
use tonpay_domain::{Asset, NanoAmount, TonAddress};

use crate::boc::serialize_boc_base64;
use crate::jetton::{DEFAULT_JETTON_ATTACH_TON, DEFAULT_JETTON_FORWARD_TON};
use crate::message::build_text_comment_cell;
use crate::TonError;

/// Builds a `ton://transfer/<addr>?amount=...&text=...` (or Jetton `jetton=<master>`) deeplink.
pub fn build_ton_deeplink(
    merchant_address: &TonAddress,
    asset: &Asset,
    amount: NanoAmount,
    comment: &str,
) -> String {
    let dest = merchant_address.to_non_bounceable();
    let encoded_text = urlencoding::encode(comment);
    match asset {
        Asset::Ton => format!(
            "ton://transfer/{dest}?amount={}&text={encoded_text}",
            amount.as_u128()
        ),
        Asset::Jetton { master } => format!(
            "ton://transfer/{dest}?amount={}&jetton={}&text={encoded_text}",
            amount.as_u128(),
            master.to_bounceable()
        ),
    }
}

/// Builds a ready-to-submit TonConnect v2 `sendTransaction` JSON payload.
///
/// For native TON, targets the merchant directly with an encoded text-comment BoC payload.
/// For Jettons, embeds metadata and comment payload so TonConnect-compatible wallets/dApps can
/// attach the sender's Jetton Wallet transfer cleanly.
pub fn build_tonconnect_payload(
    merchant_address: &TonAddress,
    asset: &Asset,
    amount: NanoAmount,
    comment: &str,
    valid_until_unix: i64,
) -> Result<Value, TonError> {
    let comment_cell = build_text_comment_cell(comment)?;
    let comment_boc = serialize_boc_base64(&comment_cell);

    match asset {
        Asset::Ton => Ok(json!({
            "validUntil": valid_until_unix,
            "messages": [
                {
                    "address": merchant_address.to_non_bounceable(),
                    "amount": amount.as_u128().to_string(),
                    "payload": comment_boc
                }
            ]
        })),
        Asset::Jetton { master } => Ok(json!({
            "validUntil": valid_until_unix,
            "asset": "JETTON",
            "jettonMaster": master.to_bounceable(),
            "jettonAmount": amount.as_u128().to_string(),
            "recipient": merchant_address.to_non_bounceable(),
            "comment": comment,
            "forwardPayloadBoc": comment_boc,
            "recommendedAttachTon": DEFAULT_JETTON_ATTACH_TON.as_u128().to_string(),
            "recommendedForwardTon": DEFAULT_JETTON_FORWARD_TON.as_u128().to_string(),
            "messages": [
                {
                    "address": merchant_address.to_non_bounceable(),
                    "amount": DEFAULT_JETTON_ATTACH_TON.as_u128().to_string(),
                    "payload": comment_boc
                }
            ]
        })),
    }
}
