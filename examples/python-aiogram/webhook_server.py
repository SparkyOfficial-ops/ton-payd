import json
import logging
import os

from aiohttp import web

from webhook_verify import verify_tonpay_signature

WEBHOOK_SECRET = os.environ.get("TONPAY_WEBHOOK_SECRET", "whsec_demo")
log = logging.getLogger("tonpay.webhooks")


async def handle_webhook(request: web.Request) -> web.Response:
    raw_body = await request.read()
    signature = request.headers.get("X-TonPay-Signature")
    if not verify_tonpay_signature(WEBHOOK_SECRET, signature, raw_body):
        return web.json_response({"error": "invalid signature"}, status=401)

    event = json.loads(raw_body)
    event_type = event.get("event")
    if event_type == "invoice.paid":
        log.info("Invoice PAID: %s (%s)", event.get("invoice_id"), event.get("received_amount"))
    elif event_type == "payout.confirmed":
        log.info("Payout CONFIRMED: %s", event.get("payout_id"))
    elif event_type == "batch.manual_review":
        log.critical("MANUAL_REVIEW ALERT for batch %s: %s", event.get("batch_id"), event.get("reason"))

    return web.json_response({"ok": True})


def create_app() -> web.Application:
    app = web.Application()
    app.router.add_post("/webhooks/ton-payd", handle_webhook)
    return app


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO)
    web.run_app(create_app(), host="0.0.0.0", port=3002)
