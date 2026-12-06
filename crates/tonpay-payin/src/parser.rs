use tonpay_domain::{Asset, NanoAmount, TonAddress};
use tonpay_ton::{
    deserialize_boc_base64, parse_binary_comment_cell, parse_jetton_transfer_notification,
    parse_text_comment_cell, ChainTransaction,
};
use tracing::debug;

use crate::antispoof::JettonAntiSpoofVerifier;
use crate::memo::{format_binary_memo, normalize_memo};
use crate::PayInError;

/// Verified incoming payment extracted from an on-chain TON transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPayment {
    pub tx_hash: String,
    pub msg_hash: String,
    pub lt: i64,
    pub utime: i64,
    pub source: TonAddress,
    pub asset: Asset,
    pub amount: NanoAmount,
    pub memo: Option<String>,
}

/// Outcome of inspecting an incoming transaction on the merchant address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseOutcome {
    Payment(ParsedPayment),
    IgnoredBounced,
    IgnoredNoIncomingMsg,
    IgnoredZeroValue,
    RejectedSpoofedJetton { source: TonAddress },
}

/// Parses native TON transfers and TEP-74 Jetton `transfer_notification` messages with strict
/// anti-spoofing and `!bounced` checks.
pub async fn parse_chain_transaction(
    tx: &ChainTransaction,
    antispoof: &JettonAntiSpoofVerifier,
) -> Result<ParseOutcome, PayInError> {
    let Some(in_msg) = &tx.in_msg else {
        return Ok(ParseOutcome::IgnoredNoIncomingMsg);
    };

    // Never credit bounced messages!
    if in_msg.bounced {
        debug!(tx_hash = %tx.tx_hash, "ignoring bounced incoming message");
        return Ok(ParseOutcome::IgnoredBounced);
    }

    let Some(source) = in_msg.source else {
        // External message (no internal sender)
        return Ok(ParseOutcome::IgnoredNoIncomingMsg);
    };

    // 1. Inspect message body BoC if present (needed for TEP-74 transfer_notification & binary comments)
    if let Some(body_b64) = &in_msg.body_boc_base64 {
        if let Ok(cell) = deserialize_boc_base64(body_b64) {
            // Check if this is a TEP-74 `transfer_notification (0x7362d09c)`
            if let Ok(Some(notif)) = parse_jetton_transfer_notification(&cell) {
                // CRITICAL ANTI-SPOOFING CHECK:
                // in_msg.source MUST equal expected_jetton_wallet(jetton_master, merchant_address)!
                let Some(verified_master) =
                    antispoof.verify_jetton_wallet_source(&source).await?
                else {
                    return Ok(ParseOutcome::RejectedSpoofedJetton { source });
                };

                if notif.amount.is_zero() {
                    return Ok(ParseOutcome::IgnoredZeroValue);
                }

                let memo = notif
                    .forward_comment
                    .as_deref()
                    .and_then(normalize_memo)
                    .or_else(|| notif.forward_binary_tag.map(format_binary_memo));

                return Ok(ParseOutcome::Payment(ParsedPayment {
                    tx_hash: tx.tx_hash.clone(),
                    msg_hash: in_msg.msg_hash.clone(),
                    lt: tx.lt,
                    utime: tx.utime,
                    source: notif.sender,
                    asset: Asset::Jetton {
                        master: verified_master,
                    },
                    amount: notif.amount,
                    memo,
                }));
            }

            // Otherwise try parsing native TON text or binary comment from BoC
            if in_msg.value.is_zero() {
                return Ok(ParseOutcome::IgnoredZeroValue);
            }
            let memo = parse_text_comment_cell(&cell)
                .as_deref()
                .and_then(normalize_memo)
                .or_else(|| parse_binary_comment_cell(&cell).map(format_binary_memo))
                .or_else(|| in_msg.text_comment.as_deref().and_then(normalize_memo));

            return Ok(ParseOutcome::Payment(ParsedPayment {
                tx_hash: tx.tx_hash.clone(),
                msg_hash: in_msg.msg_hash.clone(),
                lt: tx.lt,
                utime: tx.utime,
                source,
                asset: Asset::Ton,
                amount: in_msg.value,
                memo,
            }));
        }
    }

    // 2. Fallback: native TON transfer with pre-decoded text comment or no body
    if in_msg.value.is_zero() {
        return Ok(ParseOutcome::IgnoredZeroValue);
    }
    let memo = in_msg.text_comment.as_deref().and_then(normalize_memo);

    Ok(ParseOutcome::Payment(ParsedPayment {
        tx_hash: tx.tx_hash.clone(),
        msg_hash: in_msg.msg_hash.clone(),
        lt: tx.lt,
        utime: tx.utime,
        source,
        asset: Asset::Ton,
        amount: in_msg.value,
        memo,
    }))
}
