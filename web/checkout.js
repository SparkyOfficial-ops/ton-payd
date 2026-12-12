(function () {
  const pathParts = window.location.pathname.split("/").filter(Boolean);
  const invoiceId = pathParts[pathParts.length - 1];
  let tonconnectJson = "";

  function formatUnits(nanoStr, decimals) {
    const n = BigInt(nanoStr || "0");
    const scale = 10n ** BigInt(decimals);
    const whole = n / scale;
    const frac = n % scale;
    if (frac === 0n) return whole.toString();
    const fracStr = frac.toString().padStart(decimals, "0").replace(/0+$/, "");
    return `${whole}.${fracStr}`;
  }

  async function loadInvoice() {
    try {
      const resp = await fetch(`/api/v1/public/invoices/${encodeURIComponent(invoiceId)}`);
      if (!resp.ok) {
        throw new Error(`Invoice not found (HTTP ${resp.status})`);
      }
      const data = await resp.json();
      const inv = data.invoice;

      document.getElementById("loading-view").classList.add("hidden");
      document.getElementById("error-view").classList.add("hidden");
      document.getElementById("invoice-view").classList.remove("hidden");

      const isTon = inv.asset === "TON";
      const decimals = isTon ? 9 : 6;
      const symbol = isTon ? "TON" : "JETTON";

      document.getElementById("amount-display").textContent =
        `${formatUnits(inv.expected_amount, decimals)} ${symbol}`;
      document.getElementById("asset-display").textContent = inv.asset;

      const exp = BigInt(inv.expected_amount || "1");
      const rec = BigInt(inv.received_amount || "0");
      const pct = exp > 0n ? Number((rec * 100n) / exp) : 0;
      document.getElementById("progress-fill").style.width = `${Math.min(100, pct)}%`;
      document.getElementById("received-display").textContent =
        `Received: ${formatUnits(inv.received_amount, decimals)} ${symbol} (${Math.min(100, pct)}%)`;

      const badge = document.getElementById("status-badge");
      badge.textContent = inv.status;
      badge.className = `badge badge-${inv.status.toLowerCase()}`;

      document.getElementById("qr-container").innerHTML = data.qr_svg;
      document.getElementById("pay-address").textContent = data.pay_address;
      document.getElementById("pay-memo").textContent = data.comment;
      document.getElementById("deeplink-btn").href = data.ton_deeplink;
      document.getElementById("invoice-id-label").textContent = `ID: ${inv.id}`;
      document.getElementById("ttl-label").textContent =
        `Expires: ${new Date(inv.expires_at).toLocaleString()}`;
      tonconnectJson = JSON.stringify(data.tonconnect_payload, null, 2);

      if (!["PAID", "OVERPAID", "EXPIRED"].includes(inv.status)) {
        setTimeout(loadInvoice, 3000);
      }
    } catch (err) {
      document.getElementById("loading-view").classList.add("hidden");
      const el = document.getElementById("error-view");
      el.textContent = err.message;
      el.classList.remove("hidden");
    }
  }

  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const target = document.getElementById(btn.getAttribute("data-copy"));
      if (!target) return;
      await navigator.clipboard.writeText(target.textContent);
      const prev = btn.textContent;
      btn.textContent = "Copied";
      setTimeout(() => (btn.textContent = prev), 1500);
    });
  });

  document.getElementById("copy-tc-btn").addEventListener("click", async () => {
    if (!tonconnectJson) return;
    await navigator.clipboard.writeText(tonconnectJson);
    const btn = document.getElementById("copy-tc-btn");
    btn.textContent = "Copied TonConnect JSON";
    setTimeout(() => (btn.textContent = "Copy TonConnect Payload JSON"), 1600);
  });

  loadInvoice();
})();
