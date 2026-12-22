import asyncio
import os
import time

from aiogram import Bot, Dispatcher
from aiogram.filters import Command
from aiogram.types import InlineKeyboardButton, InlineKeyboardMarkup, Message

from tonpay_client import TonPayClient

TONPAY_URL = os.environ.get("TONPAY_URL", "http://127.0.0.1:8080")
TONPAY_API_KEY = os.environ.get("TONPAY_API_KEY", "tp_admin_demo")
BOT_TOKEN = os.environ["TELEGRAM_BOT_TOKEN"]

dp = Dispatcher()
tonpay = TonPayClient(TONPAY_URL, TONPAY_API_KEY)


@dp.message(Command("pay"))
async def cmd_pay(message: Message) -> None:
    user_id = message.from_user.id if message.from_user else 0
    invoice = await tonpay.create_invoice(
        external_id=f"pybot_{user_id}_{int(time.time())}",
        asset="USDT",
        amount_nano=10_000_000,  # 10.00 USDT (6 decimals)
        ttl_sec=1800,
        metadata={"tg_user_id": user_id},
    )
    kb = InlineKeyboardMarkup(
        inline_keyboard=[
            [InlineKeyboardButton(text="Open TON Wallet", url=invoice["ton_deeplink"])],
            [InlineKeyboardButton(text="Hosted Checkout Page", url=invoice["hosted_url"])],
        ]
    )
    await message.answer(
        f"Pay 10 USDT\nAddress: `{invoice['pay_address']}`\nMemo: `{invoice['comment']}`",
        parse_mode="Markdown",
        reply_markup=kb,
    )


async def main() -> None:
    bot = Bot(token=BOT_TOKEN)
    try:
        await dp.start_polling(bot)
    finally:
        await tonpay.close()


if __name__ == "__main__":
    asyncio.run(main())
