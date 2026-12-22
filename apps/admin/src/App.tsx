import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  Activity,
  AlertOctagon,
  CheckCircle2,
  FileCheck,
  RefreshCw,
  Server,
  Shield,
  Sliders,
  Users,
} from "lucide-react";
import {
  ForexApiClient,
  type AdminUserDto,
  type AuditLogDto,
  type ExposureRowDto,
  type InstrumentDto,
  type LpHealthDto,
  type RawFixLogDto,
  type ReconciliationReportDto,
  type RiskLimitsDto,
  type RoutingSnapshotDto,
} from "@forex/api-client";
import { BrandLogo } from "./BrandLogo";

const API_BASE = (() => {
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
})();

const client = new ForexApiClient(API_BASE);

type Section =
  | "risk"
  | "lps"
  | "instruments"
  | "users"
  | "exposure"
  | "audit"
  | "reconciliation";

export function App() {
  const [authed, setAuthed] = useState(false);
  const [email, setEmail] = useState("admin@diin.dev");
  const [password, setPassword] = useState("Admin@2026");
  const [apiUrl, setApiUrl] = useState(client.getBaseUrl());
  const [loginError, setLoginError] = useState<string | null>(null);
  const [section, setSection] = useState<Section>("risk");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  const [users, setUsers] = useState<AdminUserDto[]>([]);
  const [instruments, setInstruments] = useState<InstrumentDto[]>([]);
  const [risk, setRisk] = useState<RiskLimitsDto | null>(null);
  const [lps, setLps] = useState<LpHealthDto[]>([]);
  const [exposure, setExposure] = useState<ExposureRowDto[]>([]);
  const [audit, setAudit] = useState<AuditLogDto[]>([]);
  const [recon, setRecon] = useState<ReconciliationReportDto | null>(null);
  const [fixLogs, setFixLogs] = useState<RawFixLogDto[]>([]);
  const [routing, setRouting] = useState<RoutingSnapshotDto[]>([]);
  const [editingInst, setEditingInst] = useState<InstrumentDto | null>(null);
  const [instDraft, setInstDraft] = useState<Record<string, string>>({});

  const [killReason, setKillReason] = useState("Desk emergency halt test");
  const [riskDraft, setRiskDraft] = useState<Record<string, string>>({});

  const refreshAll = useCallback(async () => {
    const [u, inst, r, lpList, exp, aud, rec, fix, rt] = await Promise.all([
      client.adminUsers(),
      client.instruments(),
      client.adminRisk(),
      client.adminLps(),
      client.adminExposure(),
      client.adminAuditLog(),
      client.adminReconciliation(),
      client.adminFixMessages(),
      client.adminRouting(),
    ]);
    setUsers(u);
    setInstruments(inst);
    setRisk(r);
    setRiskDraft({
      max_order_lots: r.max_order_lots,
      max_net_exposure_lots: r.max_net_exposure_lots,
      max_price_deviation_pips: r.max_price_deviation_pips,
      margin_call_level_pct: r.margin_call_level_pct,
      stop_out_level_pct: r.stop_out_level_pct,
      stale_quote_ms: String(r.stale_quote_ms),
    });
    setLps(lpList);
    setExposure(exp);
    setAudit(aud);
    setRecon(rec);
    setFixLogs(fix);
    setRouting(rt);
  }, []);

  useEffect(() => {
    if (!authed) return;
    const id = window.setInterval(() => {
      void refreshAll();
    }, 4000);
    return () => clearInterval(id);
  }, [authed, refreshAll]);

  const handleLogin = async (e: FormEvent) => {
    e.preventDefault();
    setLoginError(null);
    try {
      if (apiUrl.trim()) {
        client.setBaseUrl(apiUrl.trim());
      }
      const res = await client.login({
        email,
        password,
        device_name: "Admin Web Console",
        platform: "web",
      });
      if (res.access_token && res.refresh_token) {
        client.setTokens(res.access_token, res.refresh_token);
        await refreshAll();
        setAuthed(true);
      }
    } catch (err) {
      setLoginError(err instanceof Error ? err.message : "Login failed");
    }
  };

  if (!authed) {
    return (
      <div
        style={{
          minHeight: "100vh",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          padding: 20,
        }}
      >
        <form
          onSubmit={handleLogin}
          className="card"
          style={{ width: 390, padding: 24, display: "flex", flexDirection: "column", gap: 12 }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <BrandLogo size={32} subtitle="Risk Desk, LP Routing & Compliance" />
          </div>

          {loginError && (
            <div style={{ color: "#fca5a5", fontSize: 12 }}>{loginError}</div>
          )}

          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span style={{ fontSize: 11, color: "var(--muted)" }}>Admin Email</span>
            <input
              className="input"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
            />
          </label>
          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span style={{ fontSize: 11, color: "var(--muted)" }}>Password</span>
            <input
              className="input"
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
            />
          </label>
          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <span style={{ fontSize: 11, color: "var(--muted)" }}>Backend API URL</span>
            <input
              className="input mono"
              value={apiUrl}
              onChange={(e) => setApiUrl(e.target.value)}
              placeholder="http://127.0.0.1:8080"
            />
          </label>
          <button className="btn btn-green" type="submit" style={{ justifyContent: "center" }}>
            Sign In to Admin Desk
          </button>
          <div style={{ fontSize: 11, color: "var(--muted)" }}>
            Seeded Admin: <code>admin@diin.dev</code> / <code>Admin@2026</code>
          </div>
        </form>
      </div>
    );
  }

  return (
    <div style={{ minHeight: "100vh", display: "flex", flexDirection: "column" }}>
      <div
        style={{
          background: "#172554",
          borderBottom: "1px solid #3b82f6",
          padding: "5px 16px",
          fontSize: 11,
          display: "flex",
          justifyContent: "space-between",
        }}
      >
        <span>
          <strong>RBI Compliance Gate Active:</strong> Demo LP accounts only. Real client money blocked.
        </span>
        <span className="mono">{email}</span>
      </div>

      <header
        style={{
          background: "var(--surface)",
          borderBottom: "1px solid var(--border)",
          padding: "10px 16px",
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
          <BrandLogo size={28} />
          {risk?.kill_switch_active ? (
            <span className="pill pill-bad">KILL SWITCH ENGAGED</span>
          ) : (
            <span className="pill pill-ok">TRADING ACTIVE (DEMO)</span>
          )}
        </div>
        <div style={{ display: "flex", gap: 8 }}>
          {statusMsg && (
            <span className="pill pill-info" style={{ alignSelf: "center" }}>
              {statusMsg}
            </span>
          )}
          <button className="btn" onClick={() => void refreshAll()}>
            <RefreshCw size={13} /> Refresh
          </button>
        </div>
      </header>

      <div style={{ display: "flex", flex: 1 }}>
        <aside
          style={{
            width: 220,
            background: "var(--surface)",
            borderRight: "1px solid var(--border)",
            padding: 10,
            display: "flex",
            flexDirection: "column",
            gap: 4,
          }}
        >
          {(
            [
              ["risk", "Risk & Kill Switch", AlertOctagon],
              ["lps", "LP Status & FIX", Server],
              ["instruments", "Symbols & Markup", Sliders],
              ["users", "Users & Roles", Users],
              ["exposure", "Net Exposure", Activity],
              ["reconciliation", "Reconciliation", FileCheck],
              ["audit", "Audit Log", Shield],
            ] as const
          ).map(([key, label, Icon]) => (
            <button
              key={key}
              className="btn"
              onClick={() => setSection(key)}
              style={{
                justifyContent: "flex-start",
                borderColor: section === key ? "var(--blue)" : "transparent",
                background: section === key ? "rgba(56,189,248,0.14)" : "transparent",
              }}
            >
              <Icon size={14} /> {label}
            </button>
          ))}
        </aside>

        <main style={{ flex: 1, padding: 16, display: "flex", flexDirection: "column", gap: 16 }}>
          {section === "risk" && risk && (
            <>
              <div className="card">
                <div className="card-head">
                  <span>Global Kill Switch</span>
                  <span className={`pill ${risk.kill_switch_active ? "pill-bad" : "pill-ok"}`}>
                    {risk.kill_switch_active ? "HALTED" : "NORMAL"}
                  </span>
                </div>
                <div style={{ padding: 14, display: "flex", gap: 10, alignItems: "center" }}>
                  <input
                    className="input"
                    style={{ flex: 1 }}
                    value={killReason}
                    onChange={(e) => setKillReason(e.target.value)}
                    placeholder="Audit reason for kill switch toggle"
                  />
                  <button
                    className={`btn ${risk.kill_switch_active ? "btn-green" : "btn-red"}`}
                    onClick={async () => {
                      await client.adminKillSwitch(!risk.kill_switch_active, killReason);
                      setStatusMsg(
                        !risk.kill_switch_active ? "Kill switch activated" : "Trading resumed",
                      );
                      await refreshAll();
                    }}
                  >
                    <AlertOctagon size={14} />
                    {risk.kill_switch_active ? "Resume Trading" : "ENGAGE KILL SWITCH"}
                  </button>
                </div>
              </div>

              <div className="card">
                <div className="card-head">
                  <span>Server-Side Risk Limits</span>
                  <button
                    className="btn btn-green"
                    onClick={async () => {
                      await client.adminUpdateRisk({
                        max_order_lots: riskDraft.max_order_lots,
                        max_net_exposure_lots: riskDraft.max_net_exposure_lots,
                        max_price_deviation_pips: riskDraft.max_price_deviation_pips,
                        margin_call_level_pct: riskDraft.margin_call_level_pct,
                        stop_out_level_pct: riskDraft.stop_out_level_pct,
                        stale_quote_ms: Number(riskDraft.stale_quote_ms) || 2000,
                      });
                      setStatusMsg("Risk policy saved");
                      await refreshAll();
                    }}
                  >
                    Save Policy
                  </button>
                </div>
                <div
                  style={{
                    padding: 14,
                    display: "grid",
                    gridTemplateColumns: "repeat(3, minmax(180px, 1fr))",
                    gap: 12,
                  }}
                >
                  {[
                    ["max_order_lots", "Max Order Lots"],
                    ["max_net_exposure_lots", "Max Net Exposure Lots"],
                    ["max_price_deviation_pips", "Max Price Deviation (pips)"],
                    ["margin_call_level_pct", "Margin Call Level (%)"],
                    ["stop_out_level_pct", "Stop-Out Level (%)"],
                    ["stale_quote_ms", "Stale Quote Threshold (ms)"],
                  ].map(([k, label]) => (
                    <label key={k} style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                      <span style={{ fontSize: 11, color: "var(--muted)" }}>{label}</span>
                      <input
                        className="input mono"
                        value={riskDraft[k] ?? ""}
                        onChange={(e) =>
                          setRiskDraft((d) => ({ ...d, [k]: e.target.value }))
                        }
                      />
                    </label>
                  ))}
                </div>
              </div>
            </>
          )}

          {section === "lps" && (
            <>
              <div className="card">
                <div className="card-head">
                  <span>Liquidity Providers &amp; Smart Order Routing</span>
                </div>
                <table>
                  <thead>
                    <tr>
                      <th>LP ID</th>
                      <th>Protocol</th>
                      <th>Status</th>
                      <th>Enabled</th>
                      <th>Latency</th>
                      <th>Fill Ratio</th>
                      <th>Sent / Rejected</th>
                      <th>Priority</th>
                      <th>Failover Control</th>
                    </tr>
                  </thead>
                  <tbody>
                    {lps.map((lp) => (
                      <tr key={lp.lp_id}>
                        <td style={{ fontWeight: 700 }}>{lp.lp_id}</td>
                        <td className="mono">{lp.protocol}</td>
                        <td>
                          <span className={`pill ${lp.connected ? "pill-ok" : "pill-bad"}`}>
                            {lp.connected ? "CONNECTED" : "OFFLINE"}
                          </span>
                        </td>
                        <td>{lp.enabled ? "Yes" : "Disabled"}</td>
                        <td className="mono">{lp.avg_latency_ms} ms</td>
                        <td className="mono">{lp.fill_ratio_pct}%</td>
                        <td className="mono">
                          {lp.orders_sent} / {lp.orders_rejected}
                        </td>
                        <td className="mono">#{lp.priority_weight}</td>
                        <td>
                          <button
                            className={`btn ${lp.enabled ? "btn-red" : "btn-green"}`}
                            onClick={async () => {
                              await client.adminToggleLp(lp.lp_id, !lp.enabled);
                              setStatusMsg(`Toggled ${lp.lp_id}`);
                              await refreshAll();
                            }}
                          >
                            {lp.enabled ? "Disable LP" : "Enable LP"}
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="card">
                <div className="card-head">
                  <span>Smart Order Router — Live Best Execution Matrix</span>
                </div>
                <table>
                  <thead>
                    <tr>
                      <th>Symbol</th>
                      <th>Aggregated Bid</th>
                      <th>Aggregated Ask</th>
                      <th>Spread (pips)</th>
                      <th>Best Buy LP</th>
                      <th>Best Sell LP</th>
                    </tr>
                  </thead>
                  <tbody>
                    {routing.map((rt) => (
                      <tr key={rt.symbol}>
                        <td style={{ fontWeight: 700 }}>{rt.symbol}</td>
                        <td className="mono">{rt.bid ?? "—"}</td>
                        <td className="mono">{rt.ask ?? "—"}</td>
                        <td className="mono">{rt.spread_pips ?? "—"}</td>
                        <td>
                          <span className="pill pill-info">{rt.best_buy_lp ?? "NONE"}</span>
                        </td>
                        <td>
                          <span className="pill pill-ok">{rt.best_sell_lp ?? "NONE"}</span>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="card">
                <div className="card-head">
                  <span>FIX 4.4 Raw Message Audit (Persisted Sequence Trail)</span>
                </div>
                <table>
                  <thead>
                    <tr>
                      <th>LP</th>
                      <th>Dir</th>
                      <th>Seq</th>
                      <th>MsgType</th>
                      <th>Raw FIX Frame</th>
                    </tr>
                  </thead>
                  <tbody>
                    {fixLogs.slice(0, 20).map((f, idx) => (
                      <tr key={`${f.lp_id}-${f.seq_num}-${idx}`}>
                        <td>{f.lp_id}</td>
                        <td>{f.direction}</td>
                        <td className="mono">{f.seq_num}</td>
                        <td className="mono">{f.msg_type}</td>
                        <td className="mono" style={{ fontSize: 11, color: "var(--muted)" }}>
                          {f.raw_fix}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </>
          )}

          {section === "instruments" && (
            <div className="card">
              <div className="card-head">
                <span>Instruments, Lot Limits, Markup &amp; Swaps</span>
              </div>
              <table>
                <thead>
                  <tr>
                    <th>Symbol</th>
                    <th>Lot Bounds</th>
                    <th>Markup (pips)</th>
                    <th>Swap L / S</th>
                    <th>Hours</th>
                    <th>Status</th>
                    <th>Quick Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {instruments.map((inst) => (
                    <tr key={inst.symbol}>
                      <td style={{ fontWeight: 700 }}>{inst.symbol}</td>
                      <td className="mono">
                        {inst.min_lot} – {inst.max_lot}
                      </td>
                      <td className="mono">{inst.markup_pips}</td>
                      <td className="mono">
                        {inst.swap_long} / {inst.swap_short}
                      </td>
                      <td style={{ color: "var(--muted)" }}>{inst.trading_hours}</td>
                      <td>
                        <span className={`pill ${inst.enabled ? "pill-ok" : "pill-bad"}`}>
                          {inst.enabled ? "ENABLED" : "DISABLED"}
                        </span>
                      </td>
                      <td style={{ display: "flex", gap: 6 }}>
                        <button
                          className="btn"
                          onClick={() => {
                            setEditingInst(inst);
                            setInstDraft({
                              min_lot: inst.min_lot,
                              max_lot: inst.max_lot,
                              markup_pips: inst.markup_pips,
                              swap_long: inst.swap_long,
                              swap_short: inst.swap_short,
                              trading_hours: inst.trading_hours,
                            });
                          }}
                        >
                          Edit Specs
                        </button>
                        <button
                          className="btn"
                          onClick={async () => {
                            await client.adminUpdateInstrument(inst.symbol, {
                              enabled: !inst.enabled,
                            });
                            await refreshAll();
                          }}
                        >
                          {inst.enabled ? "Disable" : "Enable"}
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          {section === "users" && (
            <div className="card">
              <div className="card-head">
                <span>Users, Roles &amp; Groups</span>
              </div>
              <table>
                <thead>
                  <tr>
                    <th>Email</th>
                    <th>Name</th>
                    <th>Role</th>
                    <th>Group</th>
                    <th>2FA</th>
                    <th>Balance / Equity</th>
                    <th>Status</th>
                    <th>Action</th>
                  </tr>
                </thead>
                <tbody>
                  {users.map((u) => (
                    <tr key={u.user_id}>
                      <td>{u.email}</td>
                      <td>{u.full_name}</td>
                      <td>
                        <select
                          value={u.role}
                          disabled={u.user_id === "usr_admin_1"}
                          onChange={async (e) => {
                            await client.adminUpdateUser(u.user_id, {
                              role: e.target.value,
                            });
                            setStatusMsg(`Updated role for ${u.email}`);
                            await refreshAll();
                          }}
                        >
                          <option value="trader">trader</option>
                          <option value="risk_manager">risk_manager</option>
                          <option value="admin">admin</option>
                        </select>
                      </td>
                      <td>
                        <select
                          value={u.group}
                          onChange={async (e) => {
                            await client.adminUpdateUser(u.user_id, {
                              group: e.target.value,
                            });
                            setStatusMsg(`Updated group for ${u.email}`);
                            await refreshAll();
                          }}
                        >
                          <option value="retail_demo">retail_demo</option>
                          <option value="pro_demo">pro_demo</option>
                          <option value="vip_demo">vip_demo</option>
                          <option value="desk_ops">desk_ops</option>
                        </select>
                      </td>
                      <td>{u.two_fa_enabled ? "Enabled" : "Off"}</td>
                      <td className="mono">
                        ${u.balance} / ${u.equity}
                      </td>
                      <td>
                        <span
                          className={`pill ${u.status === "active" ? "pill-ok" : "pill-bad"}`}
                        >
                          {u.status}
                        </span>
                      </td>
                      <td>
                        {u.role !== "admin" && (
                          <button
                            className="btn"
                            onClick={async () => {
                              await client.adminUpdateUser(u.user_id, {
                                status: u.status === "active" ? "suspended" : "active",
                              });
                              await refreshAll();
                            }}
                          >
                            {u.status === "active" ? "Suspend" : "Activate"}
                          </button>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}

          {section === "exposure" && (
            <div className="card">
              <div className="card-head">
                <span>Aggregate Client Net Exposure</span>
              </div>
              <table>
                <thead>
                  <tr>
                    <th>Symbol</th>
                    <th>Long Lots</th>
                    <th>Short Lots</th>
                    <th>Net Lots</th>
                    <th>Net Notional (USD)</th>
                    <th>Unrealized P&amp;L</th>
                  </tr>
                </thead>
                <tbody>
                  {exposure.length === 0 ? (
                    <tr>
                      <td colSpan={6} style={{ color: "var(--muted)", textAlign: "center" }}>
                        No open exposure across client accounts.
                      </td>
                    </tr>
                  ) : (
                    exposure.map((r) => (
                      <tr key={r.symbol}>
                        <td style={{ fontWeight: 700 }}>{r.symbol}</td>
                        <td className="mono">{r.long_lots}</td>
                        <td className="mono">{r.short_lots}</td>
                        <td className="mono">{r.net_lots}</td>
                        <td className="mono">${r.net_notional_usd}</td>
                        <td className="mono">${r.unrealized_pnl}</td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          )}

          {section === "reconciliation" && recon && (
            <div className="card">
              <div className="card-head">
                <span>Daily OMS / LP / Ledger Reconciliation</span>
                <span className={`pill ${recon.ledger_balanced ? "pill-ok" : "pill-bad"}`}>
                  {recon.status}
                </span>
              </div>
              <div
                style={{
                  padding: 16,
                  display: "grid",
                  gridTemplateColumns: "repeat(3, 1fr)",
                  gap: 12,
                }}
              >
                <div>
                  <div style={{ fontSize: 11, color: "var(--muted)" }}>Total Orders</div>
                  <div className="mono" style={{ fontSize: 18, fontWeight: 700 }}>
                    {recon.internal_orders_count}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: 11, color: "var(--muted)" }}>Total Executions</div>
                  <div className="mono" style={{ fontSize: 18, fontWeight: 700 }}>
                    {recon.internal_executions_count}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: 11, color: "var(--muted)" }}>Ledger Balanced</div>
                  <div style={{ fontSize: 16, fontWeight: 700, display: "flex", alignItems: "center", gap: 6 }}>
                    <CheckCircle2 size={16} color={recon.ledger_balanced ? "#10b981" : "#ef4444"} />
                    {recon.ledger_balanced ? "YES" : "NO"}
                  </div>
                </div>
                <div>
                  <div style={{ fontSize: 11, color: "var(--muted)" }}>Client Balance</div>
                  <div className="mono" style={{ fontSize: 16 }}>${recon.total_client_balance}</div>
                </div>
                <div>
                  <div style={{ fontSize: 11, color: "var(--muted)" }}>Client Equity</div>
                  <div className="mono" style={{ fontSize: 16 }}>${recon.total_client_equity}</div>
                </div>
                <div>
                  <div style={{ fontSize: 11, color: "var(--muted)" }}>Gross Exposure</div>
                  <div className="mono" style={{ fontSize: 16 }}>${recon.total_net_exposure_usd}</div>
                </div>
              </div>
            </div>
          )}

          {section === "audit" && (
            <div className="card">
              <div className="card-head">
                <span>Immutable Security &amp; Operations Audit Log</span>
              </div>
              <table>
                <thead>
                  <tr>
                    <th>Time (UTC)</th>
                    <th>Actor</th>
                    <th>Role</th>
                    <th>Action</th>
                    <th>Target</th>
                    <th>Details</th>
                  </tr>
                </thead>
                <tbody>
                  {audit.map((a) => (
                    <tr key={a.audit_id}>
                      <td className="mono" style={{ color: "var(--muted)" }}>
                        {a.created_at.slice(0, 19).replace("T", " ")}
                      </td>
                      <td className="mono">{a.actor_id}</td>
                      <td>{a.actor_role}</td>
                      <td style={{ fontWeight: 700 }}>{a.action}</td>
                      <td className="mono">
                        {a.target_type}:{a.target_id}
                      </td>
                      <td className="mono" style={{ color: "var(--muted)" }}>
                        {a.details_json}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </main>
      </div>

      {editingInst && (
        <div
          style={{
            position: "fixed",
            inset: 0,
            background: "rgba(0,0,0,0.65)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            zIndex: 80,
          }}
        >
          <div
            className="card"
            style={{ width: 420, padding: 18, display: "flex", flexDirection: "column", gap: 10 }}
          >
            <div style={{ fontWeight: 700, fontSize: 15 }}>
              Edit Instrument — {editingInst.symbol}
            </div>
            {[
              ["min_lot", "Min Lot"],
              ["max_lot", "Max Lot"],
              ["markup_pips", "Markup (pips)"],
              ["swap_long", "Swap Long"],
              ["swap_short", "Swap Short"],
              ["trading_hours", "Trading Hours"],
            ].map(([k, label]) => (
              <label key={k} style={{ display: "flex", flexDirection: "column", gap: 3 }}>
                <span style={{ fontSize: 11, color: "var(--muted)" }}>{label}</span>
                <input
                  className="input mono"
                  value={instDraft[k] ?? ""}
                  onChange={(e) => setInstDraft((d) => ({ ...d, [k]: e.target.value }))}
                />
              </label>
            ))}
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8, marginTop: 6 }}>
              <button className="btn" onClick={() => setEditingInst(null)}>
                Cancel
              </button>
              <button
                className="btn btn-green"
                onClick={async () => {
                  await client.adminUpdateInstrument(editingInst.symbol, {
                    min_lot: instDraft.min_lot,
                    max_lot: instDraft.max_lot,
                    markup_pips: instDraft.markup_pips,
                    swap_long: instDraft.swap_long,
                    swap_short: instDraft.swap_short,
                    trading_hours: instDraft.trading_hours,
                  });
                  setStatusMsg(`Updated ${editingInst.symbol}`);
                  setEditingInst(null);
                  await refreshAll();
                }}
              >
                Save Instrument
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export default App;
