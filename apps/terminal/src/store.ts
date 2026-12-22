import { create } from "zustand";
import {
  ForexApiClient,
  type AccountDto,
  type CandleDto,
  type ExecutionDto,
  type InstrumentDto,
  type OrderDto,
  type PositionDto,
  type QuoteDto,
  type SessionDto,
  type StatementResponse,
  type UserProfileDto,
  type WsEnvelope,
} from "@forex/api-client";

export interface AlertItem {
  id: string;
  severity: "success" | "info" | "warning" | "error";
  code: string;
  message: string;
  ts: string;
}

export type TimeframeCode = "M1" | "M5" | "M15" | "M30" | "H1" | "H4" | "D1";
export type LayoutPreset = "institutional" | "chart_focus" | "scalper";

export interface IndicatorConfig {
  sma20: boolean;
  ema50: boolean;
  rsi14: boolean;
  macd: boolean;
}

function resolveInitialApiBase(): string {
  try {
    const saved = localStorage.getItem("diinfx_api_url");
    if (saved) return saved.replace(/\/$/, "");
  } catch {
    // ignore
  }
  const envUrl = (import.meta as unknown as { env?: Record<string, string> }).env
    ?.VITE_API_URL;
  if (envUrl) return envUrl.replace(/\/$/, "");
  if (typeof window !== "undefined") {
    const { hostname, port, origin } = window.location;
    if ((hostname === "localhost" || hostname === "127.0.0.1") && port !== "80" && port !== "") {
      return "http://127.0.0.1:8080";
    }
    return origin;
  }
  return "http://127.0.0.1:8080";
}

export const apiClient = new ForexApiClient(resolveInitialApiBase());

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function loadJsonStorage<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

interface TerminalState {
  profile: UserProfileDto | null;
  account: AccountDto | null;
  instruments: InstrumentDto[];
  quotes: Record<string, QuoteDto>;
  selectedSymbol: string;
  timeframe: TimeframeCode;
  candles: CandleDto[];
  orders: OrderDto[];
  positions: PositionDto[];
  history: ExecutionDto[];
  statement: StatementResponse | null;
  sessions: SessionDto[];
  alerts: AlertItem[];
  favourites: string[];
  indicators: IndicatorConfig;
  layoutPreset: LayoutPreset;
  wsConnected: boolean;
  transportMode: "tauri-channel" | "websocket";
  lastSeq: number;
  quoteRateMs: number;

  // Actions
  setSelectedSymbol: (symbol: string) => void;
  setTimeframe: (tf: TimeframeCode) => void;
  setQuoteRateMs: (rateMs: number) => void;
  toggleFavourite: (symbol: string) => void;
  toggleIndicator: (key: keyof IndicatorConfig) => void;
  setLayoutPreset: (preset: LayoutPreset) => void;
  pushAlert: (alert: Omit<AlertItem, "id" | "ts">) => void;
  dismissAlert: (id: string) => void;

  bootstrapSession: (accessToken: string, refreshToken: string) => Promise<void>;
  refreshAllData: () => Promise<void>;
  loadCandles: (symbol?: string, tf?: TimeframeCode) => Promise<void>;
  loadSessions: () => Promise<void>;
  loadStatement: () => Promise<void>;
  startStreaming: () => Promise<void>;
  stopStreaming: () => Promise<void>;
  logout: () => Promise<void>;
}

let activeWs: WebSocket | null = null;
let reconnectTimer: number | null = null;

export const useTerminalStore = create<TerminalState>((set, get) => ({
  profile: null,
  account: null,
  instruments: [],
  quotes: {},
  selectedSymbol: "EURUSD",
  timeframe: "M5",
  candles: [],
  orders: [],
  positions: [],
  history: [],
  statement: null,
  sessions: [],
  alerts: [],
  favourites: loadJsonStorage<string[]>("diin_favourites", ["EURUSD", "GBPUSD", "USDJPY"]),
  indicators: loadJsonStorage<IndicatorConfig>("diin_indicators", {
    sma20: true,
    ema50: true,
    rsi14: false,
    macd: false,
  }),
  layoutPreset: loadJsonStorage<LayoutPreset>("diin_layout", "institutional"),
  wsConnected: false,
  transportMode: isTauriRuntime() ? "tauri-channel" : "websocket",
  lastSeq: 0,
  quoteRateMs: 100,

  setSelectedSymbol: (symbol) => {
    set({ selectedSymbol: symbol });
    void get().loadCandles(symbol, get().timeframe);
  },

  setTimeframe: (timeframe) => {
    set({ timeframe });
    void get().loadCandles(get().selectedSymbol, timeframe);
  },

  setQuoteRateMs: (quoteRateMs) => {
    set({ quoteRateMs });
    if (activeWs && activeWs.readyState === WebSocket.OPEN) {
      const symbols = get().instruments.map((i) => i.symbol);
      activeWs.send(
        JSON.stringify({
          type: "subscribe",
          symbols,
          max_rate_ms: quoteRateMs,
        }),
      );
    }
  },

  toggleFavourite: (symbol) => {
    const cur = get().favourites;
    const next = cur.includes(symbol) ? cur.filter((s) => s !== symbol) : [...cur, symbol];
    localStorage.setItem("diin_favourites", JSON.stringify(next));
    set({ favourites: next });
  },

  toggleIndicator: (key) => {
    const next = { ...get().indicators, [key]: !get().indicators[key] };
    localStorage.setItem("diin_indicators", JSON.stringify(next));
    set({ indicators: next });
  },

  setLayoutPreset: (layoutPreset) => {
    localStorage.setItem("diin_layout", JSON.stringify(layoutPreset));
    set({ layoutPreset });
  },

  pushAlert: (alert) => {
    const item: AlertItem = {
      ...alert,
      id: `${Date.now()}_${Math.random().toString(36).slice(2, 7)}`,
      ts: new Date().toISOString(),
    };
    set((s) => ({ alerts: [item, ...s.alerts].slice(0, 40) }));
  },

  dismissAlert: (id) => {
    set((s) => ({ alerts: s.alerts.filter((a) => a.id !== id) }));
  },

  bootstrapSession: async (accessToken, refreshToken) => {
    apiClient.setTokens(accessToken, refreshToken);
    if (isTauriRuntime()) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("store_refresh_token", {
          accountKey: "active_session",
          refreshToken,
        });
      } catch {
        // Ignore keyring error in unsupported environments
      }
    }
    await get().refreshAllData();
    await get().loadCandles(get().selectedSymbol, get().timeframe);
    await get().startStreaming();
  },

  refreshAllData: async () => {
    const [profile, account, instruments, quotes, orders, positions, history] =
      await Promise.all([
        apiClient.me(),
        apiClient.account(),
        apiClient.instruments(),
        apiClient.quotes(),
        apiClient.orders(),
        apiClient.positions(),
        apiClient.history(),
      ]);

    const quoteMap: Record<string, QuoteDto> = {};
    for (const q of quotes) quoteMap[q.symbol] = q;

    set({
      profile,
      account,
      instruments,
      quotes: quoteMap,
      orders,
      positions,
      history,
    });
  },

  loadCandles: async (symbol, tf) => {
    const sym = symbol || get().selectedSymbol;
    const timeframe = tf || get().timeframe;
    try {
      const candles = await apiClient.candles(sym, timeframe, 240);
      set({ candles });
    } catch {
      // Keep existing candles if transient failure
    }
  },

  loadSessions: async () => {
    const sessions = await apiClient.sessions();
    set({ sessions });
  },

  loadStatement: async () => {
    const statement = await apiClient.statements();
    set({ statement });
  },

  startStreaming: async () => {
    await get().stopStreaming();
    const token = apiClient.getAccessToken();
    if (!token) return;

    const applyWsEnvelope = (env: WsEnvelope<unknown>) => {
      if (env.seq > 0) set({ lastSeq: env.seq });
      if (env.type === "snapshot") {
        const snap = env.data as {
          quotes: QuoteDto[];
          orders: OrderDto[];
          positions: PositionDto[];
          account: AccountDto | null;
        };
        const qMap: Record<string, QuoteDto> = {};
        for (const q of snap.quotes || []) qMap[q.symbol] = q;
        set({
          quotes: qMap,
          orders: snap.orders || [],
          positions: snap.positions || [],
          account: snap.account || get().account,
        });
      } else if (env.type === "quote.tick") {
        const q = env.data as QuoteDto;
        set((s) => ({ quotes: { ...s.quotes, [q.symbol]: q } }));
      } else if (env.type === "order.updated") {
        const ord = env.data as OrderDto;
        set((s) => {
          const exists = s.orders.some((o) => o.order_id === ord.order_id);
          const next = exists
            ? s.orders.map((o) => (o.order_id === ord.order_id ? ord : o))
            : [ord, ...s.orders];
          return { orders: next };
        });
      } else if (env.type === "position.updated") {
        const pos = env.data as PositionDto & { closed?: boolean };
        set((s) => {
          if (pos.closed) {
            return {
              positions: s.positions.filter((p) => p.position_id !== pos.position_id),
            };
          }
          const exists = s.positions.some((p) => p.position_id === pos.position_id);
          const next = exists
            ? s.positions.map((p) => (p.position_id === pos.position_id ? pos : p))
            : [pos, ...s.positions];
          return { positions: next };
        });
      } else if (env.type === "account.updated") {
        set({ account: env.data as AccountDto });
      } else if (env.type === "alert.created") {
        const a = env.data as {
          severity: "success" | "info" | "warning" | "error";
          code: string;
          message: string;
        };
        get().pushAlert(a);
      }
    };

    if (isTauriRuntime()) {
      try {
        const { Channel, invoke } = await import("@tauri-apps/api/core");
        type BatchPayload =
          | { kind: "QuotesBatch"; payload: QuoteDto[] }
          | { kind: "WsMessage"; payload: WsEnvelope<unknown> }
          | { kind: "Status"; payload: { connected: boolean; message: string } };

        const channel = new Channel<BatchPayload>();
        channel.onmessage = (msg) => {
          if (msg.kind === "QuotesBatch") {
            set((s) => {
              const next = { ...s.quotes };
              for (const q of msg.payload) next[q.symbol] = q;
              return { quotes: next };
            });
          } else if (msg.kind === "WsMessage") {
            applyWsEnvelope(msg.payload);
          } else if (msg.kind === "Status") {
            set({ wsConnected: msg.payload.connected });
            if (!msg.payload.connected) {
              get().pushAlert({
                severity: "warning",
                code: "WS_DISCONNECTED",
                message: msg.payload.message,
              });
            }
          }
        };

        const wsBase = apiClient.getBaseUrl().replace(/^http/, "ws");
        const symbols = get().instruments.map((i) => i.symbol);
        await invoke("start_market_stream", {
          wsBaseUrl: wsBase,
          accessToken: token,
          symbols,
          onEvent: channel,
        });
        set({ transportMode: "tauri-channel" });
        return;
      } catch {
        // Fall through to standard WebSocket if Tauri invoke fails
      }
    }

    const wsBase = apiClient.getBaseUrl().replace(/^http/, "ws");
    const seqParam = get().lastSeq > 0 ? `&last_seq=${get().lastSeq}` : "";
    const ws = new WebSocket(
      `${wsBase}/api/v1/ws?token=${encodeURIComponent(token)}&rate_ms=50${seqParam}`,
    );
    activeWs = ws;

    ws.onopen = () => {
      set({ wsConnected: true, transportMode: "websocket" });
    };

    ws.onmessage = (evt) => {
      try {
        const parsed = JSON.parse(String(evt.data)) as WsEnvelope<unknown>;
        applyWsEnvelope(parsed);
      } catch {
        // Ignore malformed frame
      }
    };

    ws.onclose = () => {
      set({ wsConnected: false });
      if (get().profile && !reconnectTimer) {
        get().pushAlert({
          severity: "warning",
          code: "WS_RECONNECTING",
          message: "Market feed disconnected — reconnecting automatically...",
        });
        reconnectTimer = window.setTimeout(() => {
          reconnectTimer = null;
          void get().startStreaming();
        }, 1500);
      }
    };
  },

  stopStreaming: async () => {
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    if (activeWs) {
      activeWs.onclose = null;
      activeWs.close();
      activeWs = null;
    }
    if (isTauriRuntime()) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("stop_market_stream");
      } catch {
        // ignore
      }
    }
    set({ wsConnected: false });
  },

  logout: async () => {
    await get().stopStreaming();
    try {
      await apiClient.logout();
    } catch {
      // ignore
    }
    if (isTauriRuntime()) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        await invoke("clear_refresh_token", { accountKey: "active_session" });
      } catch {
        // ignore
      }
    }
    apiClient.setTokens(null, null);
    set({ profile: null, account: null, orders: [], positions: [], history: [] });
  },
}));
