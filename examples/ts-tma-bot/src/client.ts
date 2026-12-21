import type {
  CreateInvoiceRequest,
  CreatePayoutRequest,
  InvoicePaymentResponse,
  PayoutDto,
} from "./types.js";

/**
 * Lightweight zero-dependency TypeScript client for the ton-payd REST API.
 */
export class TonPayClient {
  private readonly baseUrl: string;
  private readonly apiKey: string;

  constructor(baseUrl: string, apiKey: string) {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
    this.apiKey = apiKey;
  }

  private async request<T>(path: string, init?: RequestInit): Promise<T> {
    const res = await fetch(`${this.baseUrl}${path}`, {
      ...init,
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${this.apiKey}`,
        ...(init?.headers ?? {}),
      },
    });
    if (!res.ok) {
      const text = await res.text();
      throw new Error(`ton-payd HTTP ${res.status}: ${text}`);
    }
    return (await res.json()) as T;
  }

  createInvoice(req: CreateInvoiceRequest): Promise<InvoicePaymentResponse> {
    return this.request("/api/v1/invoices", {
      method: "POST",
      body: JSON.stringify(req),
    });
  }

  getInvoice(invoiceId: string): Promise<InvoicePaymentResponse> {
    return this.request(`/api/v1/invoices/${encodeURIComponent(invoiceId)}`);
  }

  createPayout(req: CreatePayoutRequest): Promise<PayoutDto> {
    return this.request("/api/v1/payouts", {
      method: "POST",
      body: JSON.stringify(req),
    });
  }

  getPayout(payoutId: string): Promise<PayoutDto> {
    return this.request(`/api/v1/payouts/${encodeURIComponent(payoutId)}`);
  }

  getStatus(): Promise<Record<string, unknown>> {
    return this.request("/api/v1/status");
  }
}
