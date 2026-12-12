(function () {
  const keyInput = document.getElementById("api-key-input");
  const savedKey = sessionStorage.getItem("tonpay_api_key") || "";
  keyInput.value = savedKey;

  function apiHeaders() {
    const key = keyInput.value.trim();
    const headers = { "Content-Type": "application/json" };
    if (key) headers["Authorization"] = `Bearer ${key}`;
    return headers;
  }

  async function api(path, options = {}) {
    const resp = await fetch(path, { ...options, headers: apiHeaders() });
    if (!resp.ok) {
      const txt = await resp.text();
      throw new Error(`HTTP ${resp.status}: ${txt}`);
    }
    return resp.json();
  }

  function badgeHtml(status) {
    const cls = (status || "").toLowerCase();
    return `<span class="badge badge-${cls}">${status}</span>`;
  }

  async function refreshAll() {
    try {
      const status = await api("/api/v1/status");
      const tonBal = status.wallet_balance_nano
        ? (Number(BigInt(status.wallet_balance_nano) / 1_000_000n) / 1000).toFixed(3) + " TON"
        : "Pay-In Only";
      document.getElementById("stat-balance").textContent = tonBal;
      document.getElementById("stat-slots").textContent =
        status.slot_utilization_ratio !== null
          ? (status.slot_utilization_ratio * 100).toFixed(4) + "%"
          : "N/A";
      document.getElementById("stat-mr").textContent = status.manual_review_batches;
      document.getElementById("stat-dlq").textContent = status.webhook_dlq_count;

      const alertEl = document.getElementById("mr-alert");
      if (status.manual_review_batches > 0) {
        document.getElementById("mr-count").textContent = status.manual_review_batches;
        alertEl.classList.remove("hidden");
      } else {
        alertEl.classList.add("hidden");
      }

      const [batches, payouts, invoices, dlq] = await Promise.all([
        api("/api/v1/batches?limit=50"),
        api("/api/v1/payouts?limit=50"),
        api("/api/v1/invoices?limit=50"),
        api("/api/v1/webhooks/dlq?limit=50"),
      ]);

      document.getElementById("batches-tbody").innerHTML = batches
        .map((b) => {
          const actions =
            b.state === "MANUAL_REVIEW"
              ? `<button class="btn btn-ok btn-sm" onclick="resolveBatch('${b.id}','mark_confirmed')">Confirm</button>
                 <button class="btn btn-primary btn-sm" onclick="resolveBatch('${b.id}','safe_repack')">Safe Repack</button>
                 <button class="btn btn-danger btn-sm" onclick="resolveBatch('${b.id}','mark_failed')">Fail</button>`
              : "—";
          return `<tr>
            <td><code>${b.id}</code></td>
            <td><code>${b.query_id} (${b.shift}/${b.bit_number})</code></td>
            <td>${b.item_count}</td>
            <td>${badgeHtml(b.state)}</td>
            <td class="muted">${b.error_reason || "—"}</td>
            <td>${actions}</td>
          </tr>`;
        })
        .join("");

      document.getElementById("payouts-tbody").innerHTML = payouts
        .map((p) => {
          const approval =
            p.status === "PENDING_APPROVAL"
              ? `<button class="btn btn-ok btn-sm" onclick="approvePayout('${p.id}')">Approve</button>
                 <button class="btn btn-danger btn-sm" onclick="rejectPayout('${p.id}')">Reject</button>`
              : "—";
          return `<tr>
            <td><code>${p.id}</code></td>
            <td><code>${p.idempotency_key}</code></td>
            <td><code>${p.recipient.slice(0, 14)}…</code></td>
            <td>${p.asset}</td>
            <td><code>${p.amount}</code></td>
            <td>${badgeHtml(p.status)}</td>
            <td>${approval}</td>
          </tr>`;
        })
        .join("");

      document.getElementById("invoices-tbody").innerHTML = invoices
        .map((inv) => `<tr>
          <td><code>${inv.id}</code></td>
          <td><code>${inv.external_id}</code></td>
          <td>${inv.asset}</td>
          <td><code>${inv.received_amount} / ${inv.expected_amount}</code></td>
          <td><code>${inv.memo}</code></td>
          <td>${badgeHtml(inv.status)}</td>
          <td><a class="btn btn-secondary btn-sm" href="/pay/${inv.id}" target="_blank">Open</a></td>
        </tr>`)
        .join("");

      document.getElementById("webhooks-tbody").innerHTML = dlq
        .map((w) => `<tr>
          <td><code>${w.id}</code></td>
          <td><code>${w.event_type}</code></td>
          <td><code>${w.target_url}</code></td>
          <td>${w.attempts}</td>
          <td class="muted">${w.last_error || "—"}</td>
        </tr>`)
        .join("");
    } catch (err) {
      console.error("Dashboard load error:", err);
    }
  }

  window.resolveBatch = async function (batchId, resolution) {
    const note = prompt(`Confirm manual resolution (${resolution}) for batch ${batchId}. Operator note:`, "verified on-chain");
    if (!note) return;
    await api(`/api/v1/batches/${encodeURIComponent(batchId)}/resolve`, {
      method: "POST",
      body: JSON.stringify({ resolution, note }),
    });
    await refreshAll();
  };

  window.approvePayout = async function (id) {
    await api(`/api/v1/payouts/${encodeURIComponent(id)}/approve`, { method: "POST" });
    await refreshAll();
  };

  window.rejectPayout = async function (id) {
    const reason = prompt("Rejection reason:", "rejected via admin console");
    if (!reason) return;
    await api(`/api/v1/payouts/${encodeURIComponent(id)}/reject`, {
      method: "POST",
      body: JSON.stringify({ reason }),
    });
    await refreshAll();
  };

  document.getElementById("connect-btn").addEventListener("click", () => {
    sessionStorage.setItem("tonpay_api_key", keyInput.value.trim());
    refreshAll();
  });
  document.getElementById("refresh-btn").addEventListener("click", refreshAll);
  document.getElementById("drain-btn").addEventListener("click", async () => {
    await api("/api/v1/batches/drain", { method: "POST" });
    await refreshAll();
  });
  document.getElementById("replay-dlq-btn").addEventListener("click", async () => {
    await api("/api/v1/webhooks/replay", { method: "POST", body: JSON.stringify({}) });
    await refreshAll();
  });
  document.getElementById("jump-mr-btn").addEventListener("click", () => {
    document.querySelector('[data-tab="batches"]').click();
  });

  document.querySelectorAll(".tab-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".tab-btn").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      const tab = btn.getAttribute("data-tab");
      ["batches", "payouts", "invoices", "webhooks"].forEach((name) => {
        document.getElementById(`tab-${name}`).classList.toggle("hidden", name !== tab);
      });
    });
  });

  if (savedKey) refreshAll();
})();
