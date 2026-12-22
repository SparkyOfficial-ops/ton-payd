from __future__ import annotations

from typing import Any

import httpx


class TonPayClient:
    """Minimal async Python client for the ton-payd REST API."""

    def __init__(self, base_url: str, api_key: str, timeout: float = 10.0) -> None:
        self._client = httpx.AsyncClient(
            base_url=base_url.rstrip("/"),
            timeout=timeout,
            headers={
                "Authorization": f"Bearer {api_key}",
                "Content-Type": "application/json",
            },
        )

    async def close(self) -> None:
        await self._client.aclose()

    async def create_invoice(
        self,
        *,
        external_id: str,
        asset: str,
        amount_nano: int,
        ttl_sec: int = 1800,
        metadata: dict[str, Any] | None = None,
        webhook_url: str | None = None,
    ) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "external_id": external_id,
            "asset": asset,
            "amount": str(amount_nano),  # always integer string, never float!
            "ttl_sec": ttl_sec,
            "metadata": metadata or {},
        }
        if webhook_url:
            payload["webhook_url"] = webhook_url
        resp = await self._client.post("/api/v1/invoices", json=payload)
        resp.raise_for_status()
        return resp.json()

    async def create_payout(
        self,
        *,
        idempotency_key: str,
        recipient: str,
        asset: str,
        amount_nano: int,
        comment: str | None = None,
    ) -> dict[str, Any]:
        payload: dict[str, Any] = {
            "idempotency_key": idempotency_key,
            "recipient": recipient,
            "asset": asset,
            "amount": str(amount_nano),
        }
        if comment:
            payload["comment"] = comment
        resp = await self._client.post("/api/v1/payouts", json=payload)
        resp.raise_for_status()
        return resp.json()

    async def status(self) -> dict[str, Any]:
        resp = await self._client.get("/api/v1/status")
        resp.raise_for_status()
        return resp.json()
