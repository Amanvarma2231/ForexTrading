import { useEffect, useState } from "react";
import { KeyRound, Laptop, LogOut, ShieldCheck } from "lucide-react";
import { apiClient, useTerminalStore } from "../store";

export function SessionsModal({ onClose }: { onClose: () => void }) {
  const profile = useTerminalStore((s) => s.profile);
  const sessions = useTerminalStore((s) => s.sessions);
  const loadSessions = useTerminalStore((s) => s.loadSessions);
  const refreshAllData = useTerminalStore((s) => s.refreshAllData);

  const [enrollData, setEnrollData] = useState<{
    secret_base32: string;
    otpauth_uri: string;
  } | null>(null);
  const [totpCode, setTotpCode] = useState("");
  const [twoFaMsg, setTwoFaMsg] = useState<string | null>(null);

  useEffect(() => {
    void loadSessions();
  }, [loadSessions]);

  const handleRevoke = async (id: string) => {
    await apiClient.revokeSession(id);
    await loadSessions();
  };

  const handleStart2fa = async () => {
    setTwoFaMsg(null);
    try {
      const res = await apiClient.enroll2fa();
      setEnrollData(res);
    } catch (err) {
      setTwoFaMsg(err instanceof Error ? err.message : "Failed to start 2FA");
    }
  };

  const handleConfirm2fa = async () => {
    setTwoFaMsg(null);
    try {
      const res = await apiClient.confirm2fa(totpCode);
      setTwoFaMsg(res.message || "2FA enabled");
      setEnrollData(null);
      setTotpCode("");
      await refreshAllData();
    } catch (err) {
      setTwoFaMsg(err instanceof Error ? err.message : "Invalid TOTP code");
    }
  };

  return (
    <div
      style={{
        position: "fixed",
        inset: 0,
        background: "rgba(0,0,0,0.65)",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
        zIndex: 70,
      }}
    >
      <div className="panel" style={{ width: 680, maxWidth: "95vw", maxHeight: "85vh" }}>
        <div className="panel-header">
          <span style={{ display: "flex", alignItems: "center", gap: 6 }}>
            <Laptop size={14} /> Security, 2FA &amp; Active Devices
          </span>
          <button className="btn" onClick={onClose}>
            Close
          </button>
        </div>

        <div className="panel-body" style={{ display: "flex", flexDirection: "column", gap: 14, padding: 12 }}>
          <div
            style={{
              background: "var(--bg-0)",
              border: "1px solid var(--border)",
              borderRadius: 6,
              padding: 12,
              display: "flex",
              flexDirection: "column",
              gap: 8,
            }}
          >
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 6, fontWeight: 600 }}>
                <ShieldCheck size={15} color="#38bdf8" />
                Two-Factor Authentication (RFC 6238 TOTP)
              </div>
              {profile?.two_fa_enabled ? (
                <span className="badge badge-buy">2FA Active</span>
              ) : (
                <button className="btn" onClick={() => void handleStart2fa()}>
                  <KeyRound size={12} /> Enable 2FA
                </button>
              )}
            </div>

            {twoFaMsg && <div style={{ fontSize: 12, color: "var(--accent)" }}>{twoFaMsg}</div>}

            {enrollData && (
              <div style={{ display: "flex", flexDirection: "column", gap: 8, fontSize: 12 }}>
                <div>
                  Secret Key: <code className="mono">{enrollData.secret_base32}</code>
                </div>
                <div style={{ fontSize: 11, color: "var(--text-2)", wordBreak: "break-all" }}>
                  URI: <code>{enrollData.otpauth_uri}</code>
                </div>
                <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                  <input
                    className="input mono"
                    style={{ width: 140 }}
                    placeholder="6-digit code"
                    value={totpCode}
                    onChange={(e) => setTotpCode(e.target.value)}
                    maxLength={6}
                  />
                  <button className="btn btn-buy" onClick={() => void handleConfirm2fa()}>
                    Verify &amp; Activate
                  </button>
                </div>
              </div>
            )}
          </div>

          <table>
            <thead>
              <tr>
                <th>Device</th>
                <th>Platform</th>
                <th>Last Seen</th>
                <th>Status</th>
                <th>Action</th>
              </tr>
            </thead>
            <tbody>
              {sessions.map((s) => (
                <tr key={s.session_id}>
                  <td>{s.device_name}</td>
                  <td>{s.platform}</td>
                  <td className="mono" style={{ color: "var(--text-2)" }}>
                    {s.last_seen_at.slice(0, 19).replace("T", " ")}
                  </td>
                  <td>
                    {s.current ? (
                      <span className="badge badge-buy">Current</span>
                    ) : (
                      <span className="badge badge-demo">Active</span>
                    )}
                  </td>
                  <td>
                    {!s.current && (
                      <button
                        className="btn btn-danger"
                        style={{ padding: "2px 7px", fontSize: 11 }}
                        onClick={() => void handleRevoke(s.session_id)}
                      >
                        <LogOut size={11} /> Remote Logout
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}
