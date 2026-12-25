# TEP-74 Jetton Anti-Spoofing in TON

## The Attack Vector
In the TON blockchain, TEP-74 Jetton transfers notify the recipient via an internal message with op-code `0x7362d09c` (`transfer_notification`). Because any user can deploy an arbitrary contract that emits `0x7362d09c` with arbitrary `amount` and `forward_payload` text comments, naive indexers that only check the op-code and memo can be trivially tricked into crediting **fake USDT**.

## How `tonpay-payin` Closes the Attack Completely
1. **Strict Master Whitelist**: Invoices can only be created for `TON` or a Jetton Master contract explicitly listed under `[[payin.jettons]]`.
2. **Expected Jetton Wallet Verification**: On startup (and cached in `jetton_wallet_cache`), `JettonAntiSpoofVerifier` resolves the canonical `expected_jetton_wallet(jetton_master, merchant_address)` via `get_wallet_address` on the authentic Jetton Master.
3. **Mandatory Source Check**: When a `transfer_notification (0x7362d09c)` arrives on `merchant_address`, `parse_chain_transaction` requires:
   ```text
   in_msg.source == expected_jetton_wallet(jetton_master, merchant_address)
   ```
   and `!in_msg.bounced`.
4. **Hard Rejection**: Any `transfer_notification` from an unrecognized source is immediately rejected (`ParseOutcome::RejectedSpoofedJetton`), logged as a security warning, incremented on `tonpay_payin_spoof_rejected_total`, and NEVER falls through to native TON crediting for the attached 1 nanoton.
5. **Asset Match Check**: `InvoiceMatcher` additionally requires `payment.asset == invoice.asset`, preventing native TON from ever paying a USDT invoice.
