# TypeScript Telegram Mini App / Bot Example

Minimal integration showing:
- Typed `TonPayClient` SDK (`src/client.ts`)
- Constant-time `X-TonPay-Signature` HMAC-SHA256 verification (`src/webhook.ts`)
- Grammy Telegram bot issuing `ton://transfer/...` deeplinks & Hosted Checkout URLs (`src/bot.ts`)

## Run

```bash
npm install
export TONPAY_URL=http://127.0.0.1:8080
export TONPAY_API_KEY=tp_admin_...
export TONPAY_WEBHOOK_SECRET=whsec_...
export TELEGRAM_BOT_TOKEN=123456:ABC...
npm start
```
