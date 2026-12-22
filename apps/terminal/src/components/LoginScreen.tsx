import { useState, type FormEvent } from "react";
import { Globe2, Lock, KeyRound } from "lucide-react";
import { apiClient, useTerminalStore } from "../store";
import { BrandLogo } from "./BrandLogo";

export function LoginScreen() {
  const bootstrapSession = useTerminalStore((s) => s.bootstrapSession);
  const [email, setEmail] = useState("trader@diin.dev");
  const [password, setPassword] = useState("Trader@2026");
  const [challengeToken, setChallengeToken] = useState<string | null>(null);
  const [totpCode, setTotpCode] = useState("");
  const [apiUrl, setApiUrl] = useState(apiClient.getBaseUrl());
  const [showServerCfg, setShowServerCfg] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleLogin = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setLoading(true);
    try {
      const cleaned = apiUrl.trim().replace(/\/$/, "");
      if (cleaned) {
        apiClient.setBaseUrl(cleaned);
        try {
          localStorage.setItem("diinfx_api_url", cleaned);
        } catch {
          // ignore
        }
      }
      const res = await apiClient.login({
        email,
        password,
        device_name: navigator.userAgent.includes("Tauri")
          ? "Desktop Terminal"
          : "Web Terminal",
        platform: navigator.platform || "desktop",
      });
      if (res.requires_2fa && res.challenge_token) {
        setChallengeToken(res.challenge_token);
      } else if (res.access_token && res.refresh_token) {
        await bootstrapSession(res.access_token, res.refresh_token);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "Authentication failed");
    } finally {
      setLoading(false);
    }
  };

  const handle2fa = async (e: FormEvent) => {
    e.preventDefault();
    if (!challengeToken) return;
    setError(null);
    setLoading(true);
    try {
      const tokens = await apiClient.verify2fa(challengeToken, totpCode);
      await bootstrapSession(tokens.access_token, tokens.refresh_token);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Invalid 2FA code");
    } finally {
      setLoading(false);
    }
  };

  return (
    <div
      style={{
        minHeight: "100vh",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        background: "radial-gradient(circle at top, #132138 0%, #090d14 70%)",
        padding: 20,
      }}
    >
      <div
        className="panel"
        style={{
          width: "100%",
          maxWidth: 440,
          padding: 26,
          gap: 16,
          boxShadow: "0 24px 60px rgba(0, 0, 0, 0.55)",
          background: "linear-gradient(180deg, #111927 0%, #0c121d 100%)",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <BrandLogo size={36} subtitle="Global Multi-LP Execution Terminal" />
          <span
            className="badge badge-demo"
            style={{ display: "inline-flex", alignItems: "center", gap: 4 }}
          >
            <Globe2 size={11} /> GLOBAL DEMO
          </span>
        </div>

        <div
          style={{
            background: "rgba(56, 189, 248, 0.1)",
            border: "1px solid rgba(56, 189, 248, 0.35)",
            borderRadius: 6,
            padding: "8px 10px",
            fontSize: 11,
            color: "#bae6fd",
          }}
        >
          <strong>RBI Compliance Gate:</strong> Demo LP accounts only. No real
          client money permitted until RBI ETP Directions, 2025 authorization.
        </div>

        {error && (
          <div
            style={{
              background: "var(--sell-bg)",
              border: "1px solid var(--sell)",
              borderRadius: 6,
              padding: "8px 10px",
              color: "#fecaca",
              fontSize: 12,
            }}
          >
            {error}
          </div>
        )}

        {!challengeToken ? (
          <form
            onSubmit={handleLogin}
            style={{ display: "flex", flexDirection: "column", gap: 12 }}
          >
            <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
              <span style={{ fontSize: 11, color: "var(--text-2)" }}>Email</span>
              <input
                className="input"
                type="email"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                required
              />
            </label>
            <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
              <span style={{ fontSize: 11, color: "var(--text-2)" }}>
                Password
              </span>
              <input
                className="input"
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                required
              />
            </label>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <button
                type="button"
                className="btn"
                style={{ padding: "3px 8px", fontSize: 11 }}
                onClick={() => setShowServerCfg((v) => !v)}
              >
                {showServerCfg ? "Hide Backend URL" : "Backend API URL"}
              </button>
              <span className="mono" style={{ fontSize: 10, color: "var(--text-3)" }}>
                {apiUrl}
              </span>
            </div>

            {showServerCfg && (
              <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                <span style={{ fontSize: 11, color: "var(--text-2)" }}>
                  Rust Backend URL (Render / Fly.io / Local)
                </span>
                <input
                  className="input mono"
                  value={apiUrl}
                  onChange={(e) => setApiUrl(e.target.value)}
                  placeholder="https://diinfx-server.onrender.com"
                />
              </label>
            )}

            <button
              className="btn btn-buy"
              type="submit"
              disabled={loading}
              style={{ justifyContent: "center", padding: "9px 12px" }}
            >
              <Lock size={14} />
              {loading ? "Signing in..." : "Sign In to Demo Desk"}
            </button>
            <div style={{ fontSize: 11, color: "var(--text-3)", lineHeight: 1.5 }}>
              Demo Trader: <code>trader@diin.dev</code> / <code>Trader@2026</code>
              <br />
              2FA Trader: <code>trader2fa@diin.dev</code> (TOTP:{" "}
              <code>JBSWY3DPEHPK3PXP</code>)
            </div>
          </form>
        ) : (
          <form
            onSubmit={handle2fa}
            style={{ display: "flex", flexDirection: "column", gap: 12 }}
          >
            <div style={{ fontSize: 12, color: "var(--text-2)" }}>
              Enter the 6-digit TOTP authenticator code for{" "}
              <strong>{email}</strong>.
            </div>
            <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
              <span style={{ fontSize: 11, color: "var(--text-2)" }}>
                2FA Code
              </span>
              <input
                className="input mono"
                value={totpCode}
                onChange={(e) => setTotpCode(e.target.value)}
                placeholder="123456"
                maxLength={6}
                required
              />
            </label>
            <div style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="btn"
                onClick={() => setChallengeToken(null)}
              >
                Back
              </button>
              <button
                className="btn btn-buy"
                type="submit"
                disabled={loading}
                style={{ flex: 1, justifyContent: "center" }}
              >
                <KeyRound size={14} />
                {loading ? "Verifying..." : "Verify 2FA"}
              </button>
            </div>
          </form>
        )}
      </div>
    </div>
  );
}
