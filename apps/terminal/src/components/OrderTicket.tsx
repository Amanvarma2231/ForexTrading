import { useEffect, useState } from "react";
import type { OrderPreviewResponse } from "@forex/api-client";
import { apiClient, useTerminalStore } from "../store";

type OrderTypeChoice = "market" | "limit" | "stop" | "stop_limit";
type TifChoice = "GTC" | "IOC" | "FOK" | "DAY";

export function OrderTicket({
  externalSideTrigger,
}: {
  externalSideTrigger?: { side: "buy" | "sell"; seq: number } | null;
}) {
  const selectedSymbol = useTerminalStore((s) => s.selectedSymbol);
  const quote = useTerminalStore((s) => s.quotes[s.selectedSymbol]);
  const pushAlert = useTerminalStore((s) => s.pushAlert);
  const refreshAllData = useTerminalStore((s) => s.refreshAllData);

  const [side, setSide] = useState<"buy" | "sell">("buy");
  const [orderType, setOrderType] = useState<OrderTypeChoice>("market");
  const [tif, setTif] = useState<TifChoice>("GTC");
  const [volume, setVolume] = useState("0.10");
  const [limitPrice, setLimitPrice] = useState("");
  const [stopPrice, setStopPrice] = useState("");
  const [stopLoss, setStopLoss] = useState("");
  const [takeProfit, setTakeProfit] = useState("");
  const [maxSlippage, setMaxSlippage] = useState("10");
  const [preview, setPreview] = useState<OrderPreviewResponse | null>(null);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    if (externalSideTrigger) {
      setSide(externalSideTrigger.side);
    }
  }, [externalSideTrigger]);

  // Refresh margin & cost preview whenever inputs change
  useEffect(() => {
    const timer = window.setTimeout(async () => {
      if (!volume || Number(volume) <= 0) return;
      try {
        const res = await apiClient.previewOrder({
          symbol: selectedSymbol,
          side,
          type: orderType,
          volume,
          limit_price: limitPrice || undefined,
          stop_price: stopPrice || undefined,
        });
        setPreview(res);
      } catch {
        setPreview(null);
      }
    }, 180);
    return () => clearTimeout(timer);
  }, [selectedSymbol, side, orderType, volume, limitPrice, stopPrice, quote?.bid]);

  const submitOrder = async (chosenSide: "buy" | "sell") => {
    setSubmitting(true);
    setSide(chosenSide);
    const idempotencyKey =
      typeof crypto !== "undefined" && "randomUUID" in crypto
        ? crypto.randomUUID()
        : `${Date.now()}-${Math.random().toString(36).slice(2)}`;

    try {
      const accepted = await apiClient.placeOrder(
        {
          symbol: selectedSymbol,
          side: chosenSide,
          type: orderType,
          time_in_force: tif,
          volume,
          limit_price: limitPrice || undefined,
          stop_price: stopPrice || undefined,
          max_slippage_points: Number(maxSlippage) || 10,
          stop_loss: stopLoss || undefined,
          take_profit: takeProfit || undefined,
        },
        idempotencyKey,
      );
      pushAlert({
        severity: "info",
        code: "ORDER_SENT",
        message: `Order ${accepted.order_id} (${chosenSide.toUpperCase()} ${volume} ${selectedSymbol}) -> ${accepted.status}`,
      });
      await refreshAllData();
    } catch (err) {
      pushAlert({
        severity: "error",
        code: "ORDER_FAILED",
        message: err instanceof Error ? err.message : "Order failed",
      });
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="panel">
      <div className="panel-header">
        <span>Order Ticket — {selectedSymbol}</span>
        <span className="badge badge-demo">DEMO</span>
      </div>

      <div
        className="panel-body"
        style={{ padding: 10, display: "flex", flexDirection: "column", gap: 10 }}
      >
        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 6 }}>
          <button
            type="button"
            className="btn"
            onClick={() => setSide("sell")}
            style={{
              justifyContent: "space-between",
              borderColor: side === "sell" ? "var(--sell)" : undefined,
              background: side === "sell" ? "var(--sell-bg)" : undefined,
            }}
          >
            <span>SELL</span>
            <span className="mono">{quote?.bid ?? "—"}</span>
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => setSide("buy")}
            style={{
              justifyContent: "space-between",
              borderColor: side === "buy" ? "var(--buy)" : undefined,
              background: side === "buy" ? "var(--buy-bg)" : undefined,
            }}
          >
            <span>BUY</span>
            <span className="mono">{quote?.ask ?? "—"}</span>
          </button>
        </div>

        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
          <label>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginBottom: 3 }}>
              Order Type
            </div>
            <select
              value={orderType}
              onChange={(e) => setOrderType(e.target.value as OrderTypeChoice)}
            >
              <option value="market">Market</option>
              <option value="limit">Limit</option>
              <option value="stop">Stop</option>
              <option value="stop_limit">Stop-Limit</option>
            </select>
          </label>
          <label>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginBottom: 3 }}>
              Time in Force
            </div>
            <select
              value={tif}
              onChange={(e) => setTif(e.target.value as TifChoice)}
            >
              <option value="GTC">GTC</option>
              <option value="IOC">IOC</option>
              <option value="FOK">FOK</option>
              <option value="DAY">DAY</option>
            </select>
          </label>
        </div>

        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
          <label>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginBottom: 3 }}>
              Lots (Volume)
            </div>
            <input
              className="input mono"
              value={volume}
              onChange={(e) => setVolume(e.target.value)}
            />
          </label>
          <label>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginBottom: 3 }}>
              Max Slippage (pts)
            </div>
            <input
              className="input mono"
              value={maxSlippage}
              onChange={(e) => setMaxSlippage(e.target.value)}
            />
          </label>
        </div>

        <div style={{ display: "grid", gridTemplateColumns: "repeat(5, 1fr)", gap: 4 }}>
          {["0.01", "0.05", "0.10", "0.50", "1.00"].map((preset) => (
            <button
              key={preset}
              type="button"
              className="btn mono"
              onClick={() => setVolume(preset)}
              style={{
                justifyContent: "center",
                padding: "3px 4px",
                fontSize: 10,
                borderColor: volume === preset ? "var(--accent)" : undefined,
                background: volume === preset ? "rgba(56,189,248,0.16)" : undefined,
              }}
            >
              {preset}
            </button>
          ))}
        </div>

        {(orderType === "limit" || orderType === "stop_limit") && (
          <label>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginBottom: 3 }}>
              Limit Price
            </div>
            <input
              className="input mono"
              placeholder={quote?.ask ?? "1.08500"}
              value={limitPrice}
              onChange={(e) => setLimitPrice(e.target.value)}
            />
          </label>
        )}

        {(orderType === "stop" || orderType === "stop_limit") && (
          <label>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginBottom: 3 }}>
              Stop Trigger Price
            </div>
            <input
              className="input mono"
              placeholder={quote?.bid ?? "1.08300"}
              value={stopPrice}
              onChange={(e) => setStopPrice(e.target.value)}
            />
          </label>
        )}

        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
          <label>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginBottom: 3 }}>
              Stop Loss
            </div>
            <input
              className="input mono"
              placeholder="Optional"
              value={stopLoss}
              onChange={(e) => setStopLoss(e.target.value)}
            />
          </label>
          <label>
            <div style={{ fontSize: 11, color: "var(--text-2)", marginBottom: 3 }}>
              Take Profit
            </div>
            <input
              className="input mono"
              placeholder="Optional"
              value={takeProfit}
              onChange={(e) => setTakeProfit(e.target.value)}
            />
          </label>
        </div>

        {preview && (
          <div
            style={{
              background: "var(--bg-0)",
              border: "1px solid var(--border)",
              borderRadius: 6,
              padding: 8,
              fontSize: 11,
              display: "grid",
              gridTemplateColumns: "1fr 1fr",
              rowGap: 4,
            }}
          >
            <span style={{ color: "var(--text-2)" }}>Req. Margin:</span>
            <span className="mono" style={{ textAlign: "right" }}>
              ${preview.required_margin}
            </span>
            <span style={{ color: "var(--text-2)" }}>Free After:</span>
            <span
              className="mono"
              style={{
                textAlign: "right",
                color: preview.sufficient_margin ? "var(--buy)" : "var(--sell)",
              }}
            >
              ${preview.free_margin_after}
            </span>
            <span style={{ color: "var(--text-2)" }}>Pip Value:</span>
            <span className="mono" style={{ textAlign: "right" }}>
              ${preview.pip_value}/pip
            </span>
            <span style={{ color: "var(--text-2)" }}>Est. Comm:</span>
            <span className="mono" style={{ textAlign: "right" }}>
              ${preview.estimated_commission}
            </span>
          </div>
        )}

        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8, marginTop: "auto" }}>
          <button
            type="button"
            className="btn btn-sell"
            disabled={submitting}
            onClick={() => void submitOrder("sell")}
            style={{ justifyContent: "center", padding: "9px 10px" }}
          >
            SELL {volume}
          </button>
          <button
            type="button"
            className="btn btn-buy"
            disabled={submitting}
            onClick={() => void submitOrder("buy")}
            style={{ justifyContent: "center", padding: "9px 10px" }}
          >
            BUY {volume}
          </button>
        </div>

        <div style={{ fontSize: 10, color: "var(--text-3)", textAlign: "center" }}>
          Shortcuts: <code>B</code> Buy &bull; <code>S</code> Sell &bull;{" "}
          <code>Esc</code> Close Modals
        </div>
      </div>
    </div>
  );
}
