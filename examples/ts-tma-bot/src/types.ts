export interface CreateInvoiceRequest {
  amount: string; // integer base units as decimal string (never float!)
  asset: string; // "TON", "USDT", or Jetton master address
  ttl_sec?: number;
  external_id: string;
  metadata?: Record<string, unknown>;
  webhook_url?: string;
}

export interface InvoiceDto {
  id: string;
  external_id: string;
  merchant_address: string;
  asset: string;
  expected_amount: string;
  received_amount: string;
  memo: string;
  status: "PENDING" | "PARTIAL" | "PAID" | "OVERPAID" | "EXPIRED";
  expires_at: string;
  metadata: Record<string, unknown>;
}

export interface InvoicePaymentResponse {
  invoice: InvoiceDto;
  pay_address: string;
  comment: string;
  ton_deeplink: string;
  tonconnect_payload: Record<string, unknown>;
  qr_svg: string;
  hosted_url: string;
}

export interface CreatePayoutRequest {
  idempotency_key: string;
  recipient: string;
  asset: string;
  amount: string;
  comment?: string;
  bounce?: boolean;
  webhook_url?: string;
}

export interface PayoutDto {
  id: string;
  idempotency_key: string;
  batch_id: string | null;
  recipient: string;
  asset: string;
  amount: string;
  status: string;
  error_reason: string | null;
}
