# Python aiogram 3 + ton-payd Example

Demonstrates:
- Async `TonPayClient` wrapper (`tonpay_client.py`) using exact integer strings (no floats)
- Constant-time HMAC-SHA256 `X-TonPay-Signature` verification (`webhook_verify.py` + `webhook_server.py`)
- `aiogram` 3 Telegram bot generating USDT invoices with Hosted Checkout & wallet deeplinks (`bot.py`)

## Run

```bash
pip install -e .
export TONPAY_URL=http://127.0.0.1:8080
export TONPAY_API_KEY=tp_admin_...
export TONPAY_WEBHOOK_SECRET=whsec_...
export TELEGRAM_BOT_TOKEN=123456:ABC...
python webhook_server.py &
python bot.py
```
