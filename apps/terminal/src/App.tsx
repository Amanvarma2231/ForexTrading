import { useEffect, useState } from "react";
import { Globe2, Laptop, LayoutGrid, LogOut, ShieldAlert, Volume2, VolumeX, Wifi, WifiOff } from "lucide-react";
import { type LayoutPreset, useTerminalStore } from "./store";
import { BrandLogo } from "./components/BrandLogo";
import { LoginScreen } from "./components/LoginScreen";
import { MarketWatch } from "./components/MarketWatch";
import { TradingChart } from "./components/TradingChart";
import { OrderTicket } from "./components/OrderTicket";
import { Blotter } from "./components/Blotter";
import { SessionsModal } from "./components/SessionsModal";

const TIMEZONES = [
  { label: "UTC", tz: "UTC" },
  { label: "IST (Mumbai)", tz: "Asia/Kolkata" },
  { label: "London", tz: "Europe/London" },
  { label: "New York", tz: "America/New_York" },
  { label: "Tokyo", tz: "Asia/Tokyo" },
];

function playFillChime() {
  try {
    const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtx) return;
    const ctx = new AudioCtx();
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "sine";
    osc.frequency.setValueAtTime(880, ctx.currentTime);
    gain.gain.setValueAtTime(0.05, ctx.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.001, ctx.currentTime + 0.16);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start();
    osc.stop(ctx.currentTime + 0.16);
  } catch {
    // Ignore audio context block
  }
}

export function App() {
  const profile = useTerminalStore((s) => s.profile);
  const account = useTerminalStore((s) => s.account);
  const wsConnected = useTerminalStore((s) => s.wsConnected);
  const transportMode = useTerminalStore((s) => s.transportMode);
  const quoteRateMs = useTerminalStore((s) => s.quoteRateMs);
  const setQuoteRateMs = useTerminalStore((s) => s.setQuoteRateMs);
  const layoutPreset = useTerminalStore((s) => s.layoutPreset);
  const setLayoutPreset = useTerminalStore((s) => s.setLayoutPreset);
  const alerts = useTerminalStore((s) => s.alerts);
  const dismissAlert = useTerminalStore((s) => s.dismissAlert);
  const logout = useTerminalStore((s) => s.logout);

  const [showSessions, setShowSessions] = useState(false);
  const [timezone, setTimezone] = useState("UTC");
  const [clock, setClock] = useState("");
  const [soundOn, setSoundOn] = useState(true);
  const [sideTrigger, setSideTrigger] = useState<{ side: "buy" | "sell"; seq: number } | null>(
    null,
  );

  useEffect(() => {
    const updateClock = () => {
      try {
        const formatted = new Intl.DateTimeFormat("en-GB", {
          timeZone: timezone,
          hour: "2-digit",
          minute: "2-digit",
          second: "2-digit",
          hour12: false,
        }).format(new Date());
        setClock(formatted);
      } catch {
        setClock(new Date().toISOString().slice(11, 19));
      }
    };
    updateClock();
    const id = window.setInterval(updateClock, 1000);
    return () => clearInterval(id);
  }, [timezone]);

  useEffect(() => {
    if (soundOn && alerts[0]?.code === "ORDER_FILLED") {
      playFillChime();
    }
  }, [alerts, soundOn]);

  // Global keyboard shortcuts (B = Buy, S = Sell, Esc = Close modal)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
        if (e.key === "Escape") setShowSessions(false);
        return;
      }
      if (e.key === "b" || e.key === "B") {
        setSideTrigger((prev) => ({ side: "buy", seq: (prev?.seq ?? 0) + 1 }));
      } else if (e.key === "s" || e.key === "S") {
        setSideTrigger((prev) => ({ side: "sell", seq: (prev?.seq ?? 0) + 1 }));
      } else if (e.key === "Escape") {
        setShowSessions(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  if (!profile) {
    return <LoginScreen />;
  }

  return (
    <div className="terminal-shell">
      <div className="compliance-bar no-print">
        <span style={{ display: "flex", alignItems: "center", gap: 6 }}>
          <ShieldAlert size={13} />
          {profile.compliance_banner}
        </span>
        <span className="mono">
          Transport: {transportMode} &bull; {profile.email}
        </span>
      </div>

      <header className="top-nav no-print">
        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
          <BrandLogo size={28} />
          <span className="badge badge-demo">{account?.mode ?? "demo"}</span>
          {account?.kill_switch_active && (
            <span className="badge badge-sell">KILL SWITCH ACTIVE</span>
          )}
        </div>

        {account && (
          <div className="account-strip">
            <div className="stat-pill">
              <span className="label">Balance</span>
              <span className="val mono">${account.balance}</span>
            </div>
            <div className="stat-pill">
              <span className="label">Equity</span>
              <span className="val mono">${account.equity}</span>
            </div>
            <div className="stat-pill">
              <span className="label">Margin Used</span>
              <span className="val mono">${account.margin_used}</span>
            </div>
            <div className="stat-pill">
              <span className="label">Free Margin</span>
              <span className="val mono" style={{ color: "var(--buy)" }}>
                ${account.free_margin}
              </span>
            </div>
            <div className="stat-pill">
              <span className="label">Margin Level</span>
              <span className="val mono">
                {account.margin_level_pct ? `${account.margin_level_pct}%` : "∞"}
              </span>
            </div>
            <div className="stat-pill">
              <span className="label">Floating P&amp;L</span>
              <span
                className="val mono"
                style={{
                  color: Number(account.unrealized_pnl) >= 0 ? "var(--buy)" : "var(--sell)",
                }}
              >
                {Number(account.unrealized_pnl) >= 0 ? "+" : ""}
                {account.unrealized_pnl}
              </span>
            </div>
          </div>
        )}

        <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <span
            className="mono"
            style={{
              display: "inline-flex",
              alignItems: "center",
              gap: 4,
              fontSize: 11,
              color: wsConnected ? "var(--buy)" : "var(--warn)",
            }}
          >
            {wsConnected ? <Wifi size={13} /> : <WifiOff size={13} />}
            {wsConnected ? "LIVE FEED" : "RECONNECTING"}
          </span>

          <select
            value={quoteRateMs}
            onChange={(e) => setQuoteRateMs(Number(e.target.value))}
            style={{ width: 92, padding: "4px 6px", fontSize: 11 }}
            title="Quote Update Throttle Rate"
          >
            <option value={50}>50 ms</option>
            <option value={100}>100 ms</option>
            <option value={250}>250 ms</option>
            <option value={1000}>1000 ms</option>
          </select>

          <div style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
            <LayoutGrid size={13} color="#94a3b8" />
            <select
              value={layoutPreset}
              onChange={(e) => setLayoutPreset(e.target.value as LayoutPreset)}
              style={{ width: 130, padding: "4px 6px", fontSize: 11 }}
              title="Saved Workspace Layout"
            >
              <option value="institutional">Institutional</option>
              <option value="chart_focus">Chart Focus</option>
              <option value="scalper">Scalper Wide</option>
            </select>
          </div>

          <div style={{ display: "inline-flex", alignItems: "center", gap: 4 }}>
            <Globe2 size={13} color="#94a3b8" />
            <select
              value={timezone}
              onChange={(e) => setTimezone(e.target.value)}
              style={{ width: 108, padding: "4px 6px", fontSize: 11 }}
              title="Display Timezone"
            >
              {TIMEZONES.map((z) => (
                <option key={z.tz} value={z.tz}>
                  {z.label}
                </option>
              ))}
            </select>
            <span className="mono" style={{ fontSize: 11, color: "var(--text-2)", minWidth: 56 }}>
              {clock}
            </span>
          </div>

          <button
            className="btn"
            onClick={() => setSoundOn((v) => !v)}
            title={soundOn ? "Mute sound chimes" : "Enable fill chimes"}
            style={{ padding: "5px 7px" }}
          >
            {soundOn ? <Volume2 size={13} /> : <VolumeX size={13} />}
          </button>

          <button className="btn" onClick={() => setShowSessions(true)}>
            <Laptop size={13} /> Sessions
          </button>
          <button className="btn" onClick={() => void logout()}>
            <LogOut size={13} /> Logout
          </button>
        </div>
      </header>

      <main className={`workspace-grid ${layoutPreset}`}>
        <MarketWatch />
        <TradingChart />
        <OrderTicket externalSideTrigger={sideTrigger} />
        <Blotter />
      </main>

      {showSessions && <SessionsModal onClose={() => setShowSessions(false)} />}

      <div className="toast-stack no-print">
        {alerts.slice(0, 3).map((a) => (
          <div key={a.id} className={`toast ${a.severity}`}>
            <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11, fontWeight: 700 }}>
              <span>{a.code}</span>
              <button
                onClick={() => dismissAlert(a.id)}
                style={{
                  background: "none",
                  border: "none",
                  color: "var(--text-3)",
                  cursor: "pointer",
                }}
              >
                ×
              </button>
            </div>
            <div style={{ fontSize: 12, marginTop: 2 }}>{a.message}</div>
          </div>
        ))}
      </div>
    </div>
  );
}
export default App;
