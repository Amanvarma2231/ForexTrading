import { useState } from "react";
import { Download, Printer, XCircle } from "lucide-react";
import type { OrderDto, PositionDto } from "@forex/api-client";
import { apiClient, useTerminalStore } from "../store";

type TabKey = "positions" | "orders" | "history" | "statements" | "alerts";

export function Blotter() {
  const positions = useTerminalStore((s) => s.positions);
  const orders = useTerminalStore((s) => s.orders);
  const history = useTerminalStore((s) => s.history);
  const statement = useTerminalStore((s) => s.statement);
  const alerts = useTerminalStore((s) => s.alerts);
  const refreshAllData = useTerminalStore((s) => s.refreshAllData);
  const loadStatement = useTerminalStore((s) => s.loadStatement);
  const pushAlert = useTerminalStore((s) => s.pushAlert);

  const [tab, setTab] = useState<TabKey>("positions");
  const [editingPos, setEditingPos] = useState<PositionDto | null>(null);
  const [slInput, setSlInput] = useState("");
  const [tpInput, setTpInput] = useState("");
  const [editingOrder, setEditingOrder] = useState<OrderDto | null>(null);
  const [ordLimitInput, setOrdLimitInput] = useState("");
  const [ordStopInput, setOrdStopInput] = useState("");
  const [ordSlInput, setOrdSlInput] = useState("");
  const [ordTpInput, setOrdTpInput] = useState("");
  const [partialVol, setPartialVol] = useState<Record<string, string>>({});

  const openTab = (next: TabKey) => {
    setTab(next);
    if (next === "statements") {
      void loadStatement();
    }
  };

  const handleClosePosition = async (pos: PositionDto, partial?: string) => {
    try {
      const res = await apiClient.closePosition(pos.position_id, partial);
      pushAlert({
        severity: "info",
        code: "CLOSE_POSITION",
        message: res.message || `Closed ${pos.symbol}`,
      });
      await refreshAllData();
    } catch (err) {
      pushAlert({
        severity: "error",
        code: "CLOSE_ERROR",
        message: err instanceof Error ? err.message : "Close failed",
      });
    }
  };

  const handleCloseAll = async () => {
    try {
      const res = await apiClient.closeAllPositions();
      pushAlert({
        severity: "info",
        code: "CLOSE_ALL",
        message: res.message || "Closed all positions",
      });
      await refreshAllData();
    } catch (err) {
      pushAlert({
        severity: "error",
        code: "CLOSE_ALL_ERROR",
        message: err instanceof Error ? err.message : "Close all failed",
      });
    }
  };

  const handleSaveSlTp = async () => {
    if (!editingPos) return;
    try {
      await apiClient.modifyPosition(editingPos.position_id, {
        stop_loss: slInput || undefined,
        take_profit: tpInput || undefined,
      });
      setEditingPos(null);
      await refreshAllData();
    } catch (err) {
      pushAlert({
        severity: "error",
        code: "MODIFY_ERROR",
        message: err instanceof Error ? err.message : "Modify failed",
      });
    }
  };

  const handleCancelOrder = async (orderId: string) => {
    try {
      await apiClient.cancelOrder(orderId);
      await refreshAllData();
    } catch (err) {
      pushAlert({
        severity: "error",
        code: "CANCEL_ERROR",
        message: err instanceof Error ? err.message : "Cancel failed",
      });
    }
  };

  const handleSaveOrder = async () => {
    if (!editingOrder) return;
    try {
      await apiClient.modifyOrder(editingOrder.order_id, {
        limit_price: ordLimitInput || undefined,
        stop_price: ordStopInput || undefined,
        stop_loss: ordSlInput || undefined,
        take_profit: ordTpInput || undefined,
      });
      setEditingOrder(null);
      await refreshAllData();
    } catch (err) {
      pushAlert({
        severity: "error",
        code: "MODIFY_ORDER_ERROR",
        message: err instanceof Error ? err.message : "Order modify failed",
      });
    }
  };

  const handleDownloadCsv = async () => {
    try {
      const csv = await apiClient.downloadCsvStatement();
      const blob = new Blob([csv], { type: "text/csv;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `diin-forex-statement-${new Date().toISOString().slice(0, 10)}.csv`;
      a.click();
      URL.revokeObjectURL(url);
    } catch (err) {
      pushAlert({
        severity: "error",
        code: "CSV_ERROR",
        message: err instanceof Error ? err.message : "CSV export failed",
      });
    }
  };

  return (
    <div className="panel blotter-span">
      <div className="panel-header">
        <div style={{ display: "flex", gap: 6 }}>
          {(
            [
              ["positions", `Positions (${positions.length})`],
              ["orders", `Orders (${orders.length})`],
              ["history", `Executions (${history.length})`],
              ["statements", "Statements & Ledger"],
              ["alerts", `Alerts (${alerts.length})`],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              className="btn"
              onClick={() => openTab(key)}
              style={{
                padding: "3px 9px",
                fontSize: 11,
                borderColor: tab === key ? "var(--accent)" : undefined,
                background: tab === key ? "rgba(56, 189, 248, 0.16)" : undefined,
              }}
            >
              {label}
            </button>
          ))}
        </div>

        <div style={{ display: "flex", gap: 6 }}>
          {tab === "positions" && positions.length > 0 && (
            <button className="btn btn-danger" onClick={() => void handleCloseAll()}>
              <XCircle size={12} /> Close All
            </button>
          )}
          {tab === "statements" && (
            <>
              <button className="btn" onClick={() => void handleDownloadCsv()}>
                <Download size={12} /> Export CSV
              </button>
              <button className="btn" onClick={() => window.print()}>
                <Printer size={12} /> Print / PDF
              </button>
            </>
          )}
        </div>
      </div>

      <div className="panel-body">
        {tab === "positions" && (
          <table>
            <thead>
              <tr>
                <th>Symbol</th>
                <th>Side</th>
                <th>Lots</th>
                <th>Open</th>
                <th>Current</th>
                <th>SL / TP</th>
                <th>Unrealized P&amp;L</th>
                <th>LP</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {positions.length === 0 ? (
                <tr>
                  <td colSpan={9} style={{ color: "var(--text-3)", textAlign: "center", padding: 18 }}>
                    No open positions. Place a trade from the Order Ticket.
                  </td>
                </tr>
              ) : (
                positions.map((pos) => {
                  const pnl = Number(pos.unrealized_pnl);
                  return (
                    <tr key={pos.position_id}>
                      <td style={{ fontWeight: 700 }}>{pos.symbol}</td>
                      <td>
                        <span className={`badge ${pos.side === "buy" ? "badge-buy" : "badge-sell"}`}>
                          {pos.side}
                        </span>
                      </td>
                      <td className="mono">{pos.volume}</td>
                      <td className="mono">{pos.open_price}</td>
                      <td className="mono">{pos.current_price}</td>
                      <td className="mono" style={{ color: "var(--text-2)" }}>
                        {pos.stop_loss ?? "—"} / {pos.take_profit ?? "—"}
                      </td>
                      <td
                        className="mono"
                        style={{
                          fontWeight: 700,
                          color: pnl >= 0 ? "var(--buy)" : "var(--sell)",
                        }}
                      >
                        {pnl >= 0 ? "+" : ""}
                        {pos.unrealized_pnl} USD
                      </td>
                      <td style={{ color: "var(--text-3)" }}>{pos.lp_id}</td>
                      <td>
                        <div style={{ display: "flex", gap: 4, alignItems: "center" }}>
                          <button
                            className="btn"
                            style={{ padding: "2px 6px", fontSize: 11 }}
                            onClick={() => {
                              setEditingPos(pos);
                              setSlInput(pos.stop_loss ?? "");
                              setTpInput(pos.take_profit ?? "");
                            }}
                          >
                            SL/TP
                          </button>
                          <input
                            className="input mono"
                            style={{ width: 58, padding: "2px 5px", fontSize: 11 }}
                            placeholder={pos.volume}
                            value={partialVol[pos.position_id] ?? ""}
                            onChange={(e) =>
                              setPartialVol((p) => ({
                                ...p,
                                [pos.position_id]: e.target.value,
                              }))
                            }
                          />
                          <button
                            className="btn"
                            style={{ padding: "2px 6px", fontSize: 11 }}
                            onClick={() =>
                              void handleClosePosition(
                                pos,
                                partialVol[pos.position_id] || undefined,
                              )
                            }
                          >
                            {partialVol[pos.position_id] ? "Partial" : "Close"}
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        )}

        {tab === "orders" && (
          <table>
            <thead>
              <tr>
                <th>Order ID</th>
                <th>Symbol</th>
                <th>Side</th>
                <th>Type</th>
                <th>TIF</th>
                <th>Volume</th>
                <th>Filled</th>
                <th>Avg Fill</th>
                <th>Status</th>
                <th>LP</th>
                <th>Action</th>
              </tr>
            </thead>
            <tbody>
              {orders.map((o) => (
                <tr key={o.order_id}>
                  <td className="mono">{o.order_id.slice(0, 14)}</td>
                  <td style={{ fontWeight: 700 }}>{o.symbol}</td>
                  <td>
                    <span className={`badge ${o.side === "buy" ? "badge-buy" : "badge-sell"}`}>
                      {o.side}
                    </span>
                  </td>
                  <td>{o.type}</td>
                  <td>{o.time_in_force}</td>
                  <td className="mono">{o.volume}</td>
                  <td className="mono">{o.filled_volume}</td>
                  <td className="mono">{o.avg_fill_price ?? o.limit_price ?? o.stop_price ?? "—"}</td>
                  <td>
                    <span className="badge badge-demo">{o.status}</span>
                  </td>
                  <td>{o.lp_id ?? "—"}</td>
                  <td>
                    {["created", "sent", "accepted", "partially_filled", "unknown"].includes(o.status) && (
                      <div style={{ display: "flex", gap: 4 }}>
                        <button
                          className="btn"
                          style={{ padding: "2px 7px", fontSize: 11 }}
                          onClick={() => {
                            setEditingOrder(o);
                            setOrdLimitInput(o.limit_price ?? "");
                            setOrdStopInput(o.stop_price ?? "");
                            setOrdSlInput(o.stop_loss ?? "");
                            setOrdTpInput(o.take_profit ?? "");
                          }}
                        >
                          Modify
                        </button>
                        <button
                          className="btn btn-danger"
                          style={{ padding: "2px 7px", fontSize: 11 }}
                          onClick={() => void handleCancelOrder(o.order_id)}
                        >
                          Cancel
                        </button>
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}

        {tab === "history" && (
          <table>
            <thead>
              <tr>
                <th>Exec ID</th>
                <th>Order ID</th>
                <th>Symbol</th>
                <th>Side</th>
                <th>Lots</th>
                <th>Price</th>
                <th>Commission</th>
                <th>LP</th>
                <th>Time (UTC)</th>
              </tr>
            </thead>
            <tbody>
              {history.map((ex) => (
                <tr key={ex.execution_id}>
                  <td className="mono">{ex.execution_id.slice(0, 14)}</td>
                  <td className="mono">{ex.order_id.slice(0, 14)}</td>
                  <td style={{ fontWeight: 700 }}>{ex.symbol}</td>
                  <td>{ex.side.toUpperCase()}</td>
                  <td className="mono">{ex.volume}</td>
                  <td className="mono">{ex.price}</td>
                  <td className="mono">${ex.commission}</td>
                  <td>{ex.lp_id}</td>
                  <td className="mono" style={{ color: "var(--text-2)" }}>
                    {ex.executed_at.slice(0, 19).replace("T", " ")}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}

        {tab === "statements" && (
          <div>
            {statement && (
              <div
                style={{
                  padding: "10px 12px",
                  borderBottom: "1px solid var(--border)",
                  display: "flex",
                  gap: 24,
                  flexWrap: "wrap",
                  fontSize: 12,
                }}
              >
                <span>
                  <strong>Account:</strong>{" "}
                  <span className="mono">{statement.account.account_id}</span> (
                  {statement.account.mode.toUpperCase()})
                </span>
                <span>
                  <strong>Balance:</strong>{" "}
                  <span className="mono">${statement.account.balance}</span>
                </span>
                <span>
                  <strong>Equity:</strong>{" "}
                  <span className="mono">${statement.account.equity}</span>
                </span>
                <span>
                  <strong>Realized Today:</strong>{" "}
                  <span className="mono">${statement.account.realized_pnl_today}</span>
                </span>
                <span>
                  <strong>Generated:</strong>{" "}
                  <span className="mono">{statement.generated_at.slice(0, 19).replace("T", " ")} UTC</span>
                </span>
              </div>
            )}
            <table>
            <thead>
              <tr>
                <th>Seq</th>
                <th>Type</th>
                <th>Amount (USD)</th>
                <th>Balance After</th>
                <th>Ref</th>
                <th>Description</th>
                <th>Timestamp</th>
              </tr>
            </thead>
            <tbody>
              {(statement?.ledger || []).map((l) => (
                <tr key={l.entry_id}>
                  <td className="mono">#{l.seq}</td>
                  <td>{l.entry_type}</td>
                  <td
                    className="mono"
                    style={{
                      color: Number(l.amount) >= 0 ? "var(--buy)" : "var(--sell)",
                    }}
                  >
                    {l.amount}
                  </td>
                  <td className="mono">${l.balance_after}</td>
                  <td className="mono">{l.reference_id.slice(0, 12)}</td>
                  <td>{l.description}</td>
                  <td className="mono" style={{ color: "var(--text-2)" }}>
                    {l.created_at.slice(0, 19).replace("T", " ")}
                  </td>
                </tr>
              ))}
            </tbody>
            </table>
          </div>
        )}

        {tab === "alerts" && (
          <div style={{ padding: 10, display: "flex", flexDirection: "column", gap: 6 }}>
            {alerts.length === 0 ? (
              <div style={{ color: "var(--text-3)" }}>No alerts recorded yet.</div>
            ) : (
              alerts.map((a) => (
                <div
                  key={a.id}
                  style={{
                    padding: "6px 10px",
                    borderRadius: 4,
                    background: "var(--bg-0)",
                    border: "1px solid var(--border)",
                    display: "flex",
                    justifyContent: "space-between",
                  }}
                >
                  <span>
                    <strong style={{ marginRight: 8 }}>[{a.code}]</strong>
                    {a.message}
                  </span>
                  <span className="mono" style={{ color: "var(--text-3)", fontSize: 11 }}>
                    {a.ts.slice(11, 19)}
                  </span>
                </div>
              ))
            )}
          </div>
        )}
      </div>

      {editingPos && (
        <div
          style={{
            position: "fixed",
            inset: 0,
            background: "rgba(0,0,0,0.6)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            zIndex: 60,
          }}
        >
          <div className="panel" style={{ width: 340, padding: 16, gap: 10 }}>
            <div style={{ fontWeight: 700 }}>
              Modify SL / TP — {editingPos.symbol} ({editingPos.side.toUpperCase()})
            </div>
            <label>
              <div style={{ fontSize: 11, color: "var(--text-2)" }}>Stop Loss</div>
              <input
                className="input mono"
                value={slInput}
                onChange={(e) => setSlInput(e.target.value)}
              />
            </label>
            <label>
              <div style={{ fontSize: 11, color: "var(--text-2)" }}>Take Profit</div>
              <input
                className="input mono"
                value={tpInput}
                onChange={(e) => setTpInput(e.target.value)}
              />
            </label>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button className="btn" onClick={() => setEditingPos(null)}>
                Cancel
              </button>
              <button className="btn btn-buy" onClick={() => void handleSaveSlTp()}>
                Save Levels
              </button>
            </div>
          </div>
        </div>
      )}
      {editingOrder && (
        <div
          style={{
            position: "fixed",
            inset: 0,
            background: "rgba(0,0,0,0.6)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            zIndex: 60,
          }}
        >
          <div className="panel" style={{ width: 340, padding: 16, gap: 10 }}>
            <div style={{ fontWeight: 700 }}>
              Modify Order — {editingOrder.symbol} ({editingOrder.type.toUpperCase()})
            </div>
            <label>
              <div style={{ fontSize: 11, color: "var(--text-2)" }}>Limit Price</div>
              <input
                className="input mono"
                value={ordLimitInput}
                onChange={(e) => setOrdLimitInput(e.target.value)}
              />
            </label>
            <label>
              <div style={{ fontSize: 11, color: "var(--text-2)" }}>Stop Price</div>
              <input
                className="input mono"
                value={ordStopInput}
                onChange={(e) => setOrdStopInput(e.target.value)}
              />
            </label>
            <label>
              <div style={{ fontSize: 11, color: "var(--text-2)" }}>Stop Loss</div>
              <input
                className="input mono"
                value={ordSlInput}
                onChange={(e) => setOrdSlInput(e.target.value)}
              />
            </label>
            <label>
              <div style={{ fontSize: 11, color: "var(--text-2)" }}>Take Profit</div>
              <input
                className="input mono"
                value={ordTpInput}
                onChange={(e) => setOrdTpInput(e.target.value)}
              />
            </label>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button className="btn" onClick={() => setEditingOrder(null)}>
                Cancel
              </button>
              <button className="btn btn-buy" onClick={() => void handleSaveOrder()}>
                Save Order
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
