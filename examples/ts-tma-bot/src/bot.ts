import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { Bot, InlineKeyboard } from "grammy";
import { TonPayClient } from "./client.js";
import { verifyTonPayWebhook } from "./webhook.js";

const TONPAY_URL = process.env.TONPAY_URL ?? "http://127.0.0.1:8080";
const TONPAY_API_KEY = process.env.TONPAY_API_KEY ?? "tp_admin_demo";
const WEBHOOK_SECRET = process.env.TONPAY_WEBHOOK_SECRET ?? "whsec_demo";
const BOT_TOKEN = process.env.TELEGRAM_BOT_TOKEN ?? "";

const tonpay = new TonPayClient(TONPAY_URL, TONPAY_API_KEY);
const bot = new Bot(BOT_TOKEN);

// Command: /buy -> generates a non-custodial 1 TON invoice with Hosted Checkout & Tonkeeper deeplink
bot.command("buy", async (ctx) => {
  const userId = ctx.from?.id;
  if (!userId) return;

  const orderId = `tg_${userId}_${Date.now()}`;
  const resp = await tonpay.createInvoice({
    amount: "1000000000", // 1.0 TON in nanotons
    asset: "TON",
    ttl_sec: 1800,
    external_id: orderId,
    metadata: { tg_user_id: userId, item: "Pro Subscription" },
  });

  const kb = new InlineKeyboard()
    .url("Pay in TON Wallet", resp.ton_deeplink)
    .row()
    .url("Open Checkout Page", resp.hosted_url);

  await ctx.reply(
    `Invoice created!\nAmount: 1 TON\nMemo: \`${resp.comment}\`\nExpires: ${resp.invoice.expires_at}`,
    { parse_mode: "Markdown", reply_markup: kb }
  );
});

// HTTP Webhook receiver verifying X-TonPay-Signature HMAC-SHA256
const app = new Hono();
app.post("/webhooks/ton-payd", async (c) => {
  const rawBody = await c.req.text();
  const sig = c.req.header("X-TonPay-Signature");
  if (!verifyTonPayWebhook(WEBHOOK_SECRET, sig, rawBody)) {
    return c.json({ error: "invalid signature" }, 401);
  }

  const event = JSON.parse(rawBody);
  if (event.event === "invoice.paid" && event.metadata?.tg_user_id) {
    await bot.api.sendMessage(
      event.metadata.tg_user_id,
      `Payment confirmed! Invoice ${event.invoice_id} is PAID.`
    );
  } else if (event.event === "batch.manual_review") {
    console.error("CRITICAL: Highload v3 batch requires MANUAL_REVIEW:", event);
  }
  return c.json({ ok: true });
});

serve({ fetch: app.fetch, port: 3001 });
console.log("Webhook server listening on http://0.0.0.0:3001/webhooks/ton-payd");
if (BOT_TOKEN) {
  bot.start();
}
