export function BrandLogo({
  size = 28,
  showWordmark = true,
  subtitle,
}: {
  size?: number;
  showWordmark?: boolean;
  subtitle?: string;
}) {
  return (
    <div style={{ display: "inline-flex", alignItems: "center", gap: 10 }}>
      <svg
        width={size}
        height={size}
        viewBox="0 0 64 64"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        style={{ flexShrink: 0, filter: "drop-shadow(0 2px 8px rgba(56,189,248,0.22))" }}
      >
        <defs>
          <linearGradient id="diinBg" x1="0" y1="0" x2="64" y2="64" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="#13223b" />
            <stop offset="100%" stopColor="#090d14" />
          </linearGradient>
          <linearGradient id="diinLine" x1="12" y1="48" x2="52" y2="16" gradientUnits="userSpaceOnUse">
            <stop offset="0%" stopColor="#38bdf8" />
            <stop offset="100%" stopColor="#10b981" />
          </linearGradient>
        </defs>
        <rect x="2" y="2" width="60" height="60" rx="14" fill="url(#diinBg)" stroke="#263b5e" strokeWidth="2.5" />
        <rect x="15" y="31" width="5" height="16" rx="2" fill="#38bdf8" />
        <line x1="17.5" y1="26" x2="17.5" y2="51" stroke="#38bdf8" strokeWidth="2" strokeLinecap="round" />
        <rect x="26" y="23" width="5" height="19" rx="2" fill="#2dd4bf" />
        <line x1="28.5" y1="18" x2="28.5" y2="46" stroke="#2dd4bf" strokeWidth="2" strokeLinecap="round" />
        <rect x="37" y="15" width="5" height="21" rx="2" fill="#10b981" />
        <line x1="39.5" y1="11" x2="39.5" y2="41" stroke="#10b981" strokeWidth="2" strokeLinecap="round" />
        <path d="M13 46 L25 35 L35 38 L50 18" stroke="url(#diinLine)" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" />
        <path d="M43 18 L50 18 L50 25" stroke="#10b981" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
      {showWordmark && (
        <div style={{ display: "flex", flexDirection: "column", lineHeight: 1.15 }}>
          <span style={{ fontWeight: 800, fontSize: 15, letterSpacing: "-0.02em" }}>
            Diin<span style={{ color: "#38bdf8" }}>FX</span>
          </span>
          {subtitle && (
            <span style={{ fontSize: 10, color: "#94a3b8", fontWeight: 500 }}>
              {subtitle}
            </span>
          )}
        </div>
      )}
    </div>
  );
}
