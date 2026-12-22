import type {
  AccountDto,
  AdminUserDto,
  ApiErrorEnvelope,
  AuditLogDto,
  AuthTokensResponse,
  CandleDto,
  ExecutionDto,
  ExposureRowDto,
  InstrumentDto,
  LoginRequest,
  LoginResponse,
  LpHealthDto,
  OrderDto,
  OrderPreviewRequest,
  OrderPreviewResponse,
  PlaceOrderAcceptedResponse,
  PlaceOrderRequest,
  PositionDto,
  QuoteDto,
  RawFixLogDto,
  ReconciliationReportDto,
  RiskLimitsDto,
  RoutingSnapshotDto,
  SessionDto,
  StatementResponse,
  UserProfileDto,
  EnrollTwoFaResponse,
} from "./types";

export class ApiClientError extends Error {
  constructor(
    public readonly status: number,
    public readonly code: string,
    message: string,
    public readonly requestId?: string,
  ) {
    super(message);
    this.name = "ApiClientError";
  }
}

export class ForexApiClient {
  private accessToken: string | null = null;
  private refreshToken: string | null = null;

  constructor(private baseUrl: string) {}

  setBaseUrl(url: string) {
    this.baseUrl = url.replace(/\/$/, "");
  }

  setTokens(accessToken: string | null, refreshToken: string | null) {
    this.accessToken = accessToken;
    this.refreshToken = refreshToken;
  }

  getAccessToken(): string | null {
    return this.accessToken;
  }

  getBaseUrl(): string {
    return this.baseUrl;
  }

  private async request<T>(
    path: string,
    init: RequestInit = {},
    allowRefresh = true,
  ): Promise<T> {
    const headers = new Headers(init.headers);
    if (!headers.has("Content-Type") && init.body) {
      headers.set("Content-Type", "application/json");
    }
    if (this.accessToken) {
      headers.set("Authorization", `Bearer ${this.accessToken}`);
    }

    const res = await fetch(`${this.baseUrl}/api/v1${path}`, {
      ...init,
      headers,
    });

    if (res.status === 401 && allowRefresh && this.refreshToken) {
      const refreshed = await this.tryRefresh();
      if (refreshed) {
        return this.request<T>(path, init, false);
      }
    }

    if (!res.ok) {
      let code = `HTTP_${res.status}`;
      let message = res.statusText || "Request failed";
      let requestId: string | undefined;
      try {
        const body = (await res.json()) as ApiErrorEnvelope;
        if (body?.error) {
          code = body.error.code;
          message = body.error.message;
          requestId = body.error.request_id;
        }
      } catch {
        // Ignore parse failure
      }
      throw new ApiClientError(res.status, code, message, requestId);
    }

    return (await res.json()) as T;
  }

  private async tryRefresh(): Promise<boolean> {
    if (!this.refreshToken) return false;
    try {
      const res = await fetch(`${this.baseUrl}/api/v1/auth/refresh`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ refresh_token: this.refreshToken }),
      });
      if (!res.ok) return false;
      const tokens = (await res.json()) as AuthTokensResponse;
      this.accessToken = tokens.access_token;
      this.refreshToken = tokens.refresh_token;
      return true;
    } catch {
      return false;
    }
  }

  login(body: LoginRequest) {
    return this.request<LoginResponse>(
      "/auth/login",
      { method: "POST", body: JSON.stringify(body) },
      false,
    );
  }

  verify2fa(challenge_token: string, code: string) {
    return this.request<AuthTokensResponse>(
      "/auth/2fa",
      { method: "POST", body: JSON.stringify({ challenge_token, code }) },
      false,
    );
  }

  enroll2fa() {
    return this.request<EnrollTwoFaResponse>("/auth/2fa/enroll", {
      method: "POST",
      body: JSON.stringify({}),
    });
  }

  confirm2fa(code: string) {
    return this.request<{ ok: boolean; message?: string }>("/auth/2fa/confirm", {
      method: "POST",
      body: JSON.stringify({ code }),
    });
  }

  logout() {
    return this.request<{ ok: boolean }>("/auth/logout", {
      method: "POST",
      body: JSON.stringify({ refresh_token: this.refreshToken }),
    });
  }

  me() {
    return this.request<UserProfileDto>("/me");
  }

  sessions() {
    return this.request<SessionDto[]>("/sessions");
  }

  revokeSession(id: string) {
    return this.request<{ ok: boolean }>(`/sessions/${encodeURIComponent(id)}`, {
      method: "DELETE",
    });
  }

  instruments() {
    return this.request<InstrumentDto[]>("/instruments");
  }

  quotes() {
    return this.request<QuoteDto[]>("/quotes");
  }

  candles(symbol: string, timeframe = "M5", limit = 200) {
    const qs = new URLSearchParams({ symbol, timeframe, limit: String(limit) });
    return this.request<CandleDto[]>(`/candles?${qs.toString()}`);
  }

  previewOrder(body: OrderPreviewRequest) {
    return this.request<OrderPreviewResponse>("/orders/preview", {
      method: "POST",
      body: JSON.stringify(body),
    });
  }

  placeOrder(body: PlaceOrderRequest, idempotencyKey: string) {
    return this.request<PlaceOrderAcceptedResponse>("/orders", {
      method: "POST",
      headers: { "Idempotency-Key": idempotencyKey },
      body: JSON.stringify(body),
    });
  }

  orders() {
    return this.request<OrderDto[]>("/orders");
  }

  modifyOrder(
    id: string,
    body: { limit_price?: string; stop_price?: string; stop_loss?: string; take_profit?: string },
  ) {
    return this.request<OrderDto>(`/orders/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    });
  }

  cancelOrder(id: string) {
    return this.request<OrderDto>(`/orders/${encodeURIComponent(id)}`, {
      method: "DELETE",
    });
  }

  positions() {
    return this.request<PositionDto[]>("/positions");
  }

  modifyPosition(id: string, body: { stop_loss?: string; take_profit?: string }) {
    return this.request<PositionDto>(`/positions/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    });
  }

  closePosition(id: string, volume?: string) {
    return this.request<{ ok: boolean; message?: string }>(
      `/positions/${encodeURIComponent(id)}/close`,
      {
        method: "POST",
        body: JSON.stringify(volume ? { volume } : {}),
      },
    );
  }

  closeAllPositions() {
    return this.request<{ ok: boolean; message?: string }>("/positions/close-all", {
      method: "POST",
      body: JSON.stringify({}),
    });
  }

  account() {
    return this.request<AccountDto>("/account");
  }

  history() {
    return this.request<ExecutionDto[]>("/history");
  }

  statements() {
    return this.request<StatementResponse>("/statements");
  }

  async downloadCsvStatement(): Promise<string> {
    const res = await fetch(`${this.baseUrl}/api/v1/statements?format=csv`, {
      headers: this.accessToken ? { Authorization: `Bearer ${this.accessToken}` } : {},
    });
    if (!res.ok) throw new Error(`CSV download failed (${res.status})`);
    return res.text();
  }

  // Admin endpoints
  adminUsers() {
    return this.request<AdminUserDto[]>("/admin/users");
  }

  adminUpdateUser(id: string, body: { role?: string; group?: string; status?: string }) {
    return this.request<{ ok: boolean }>(`/admin/users/${encodeURIComponent(id)}`, {
      method: "PATCH",
      body: JSON.stringify(body),
    });
  }

  adminUpdateInstrument(
    symbol: string,
    body: {
      min_lot?: string;
      max_lot?: string;
      markup_pips?: string;
      swap_long?: string;
      swap_short?: string;
      trading_hours?: string;
      enabled?: boolean;
    },
  ) {
    return this.request<{ ok: boolean }>(
      `/admin/instruments/${encodeURIComponent(symbol)}`,
      { method: "PATCH", body: JSON.stringify(body) },
    );
  }

  adminRisk() {
    return this.request<RiskLimitsDto>("/admin/risk");
  }

  adminUpdateRisk(body: Partial<Omit<RiskLimitsDto, "kill_switch_active" | "demo_mode_enforced">>) {
    return this.request<RiskLimitsDto>("/admin/risk", {
      method: "PATCH",
      body: JSON.stringify(body),
    });
  }

  adminKillSwitch(active: boolean, reason: string) {
    return this.request<{ ok: boolean }>("/admin/kill-switch", {
      method: "POST",
      body: JSON.stringify({ active, reason }),
    });
  }

  adminLps() {
    return this.request<LpHealthDto[]>("/admin/lps");
  }

  adminToggleLp(lpId: string, enabled: boolean) {
    return this.request<{ ok: boolean }>(`/admin/lps/${encodeURIComponent(lpId)}/toggle`, {
      method: "POST",
      body: JSON.stringify({ enabled }),
    });
  }

  adminExposure() {
    return this.request<ExposureRowDto[]>("/admin/exposure");
  }

  adminAuditLog() {
    return this.request<AuditLogDto[]>("/admin/audit-log");
  }

  adminReconciliation() {
    return this.request<ReconciliationReportDto>("/admin/reconciliation");
  }

  adminFixMessages() {
    return this.request<RawFixLogDto[]>("/admin/fix-messages");
  }

  adminRouting() {
    return this.request<RoutingSnapshotDto[]>("/admin/routing");
  }
}

export * from "./types";
