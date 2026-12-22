import { useState } from "react";
import { AlertTriangle, Star } from "lucide-react";
import { useTerminalStore } from "../store";

export function MarketWatch() {
  const instruments = useTerminalStore((s) => s.instruments);
  const quotes = useTerminalStore((s) => s.quotes);
  const selectedSymbol = useTerminalStore((s) => s.selectedSymbol);
  const setSelectedSymbol = useTerminalStore((s) => s.setSelectedSymbol);
  const favourites = useTerminalStore((s) => s.favourites);
  const toggleFavourite = useTerminalStore((s) => s.toggleFavourite);
  const [onlyFavs, setOnlyFavs] = useState(false);

  const visible = instruments.filter(
    (inst) => !onlyFavs || favourites.includes(inst.symbol),
  );

  return (
    <div className="panel">
      <div className="panel-header">
        <span>Market Watch</span>
        <button
          className="btn"
          style={{
            padding: "2px 7px",
            fontSize: 11,
            borderColor: onlyFavs ? "var(--warn)" : undefined,
            color: onlyFavs ? "#fbbf24" : undefined,
          }}
          onClick={() => setOnlyFavs((v) => !v)}
          title="Filter favourite pairs"
        >
          <Star size={11} fill={onlyFavs ? "#fbbf24" : "none"} />
          Favs
        </button>
      </div>
      <div className="panel-body">
        <table>
          <thead>
            <tr>
              <th>Symbol</th>
              <th>Bid</th>
              <th>Ask</th>
              <th>Spd</th>
            </tr>
          </thead>
          <tbody>
            {visible.map((inst) => {
              const q = quotes[inst.symbol];
              const isSelected = selectedSymbol === inst.symbol;
              const isFav = favourites.includes(inst.symbol);
              const stale =
                q?.stale ||
                (q ? Date.now() - Date.parse(q.timestamp) > 2500 : false);

              return (
                <tr
                  key={inst.symbol}
                  onClick={() => setSelectedSymbol(inst.symbol)}
                  style={{
                    cursor: "pointer",
                    background: isSelected
                      ? "rgba(56, 189, 248, 0.13)"
                      : undefined,
                  }}
                >
                  <td>
                    <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          toggleFavourite(inst.symbol);
                        }}
                        style={{
                          background: "none",
                          border: "none",
                          padding: 0,
                          cursor: "pointer",
                          color: isFav ? "#fbbf24" : "var(--text-3)",
                        }}
                        title="Toggle favourite"
                      >
                        <Star size={11} fill={isFav ? "#fbbf24" : "none"} />
                      </button>
                      <div>
                        <div style={{ fontWeight: 700, fontSize: 12 }}>
                          {inst.symbol}
                          {stale && (
                            <span
                              title="Stale quote (>2s)"
                              style={{ marginLeft: 4, color: "var(--warn)" }}
                            >
                              <AlertTriangle size={11} />
                            </span>
                          )}
                        </div>
                        <div style={{ fontSize: 10, color: "var(--text-3)" }}>
                          H:{q?.high_24h ?? "-"} L:{q?.low_24h ?? "-"}
                        </div>
                      </div>
                    </div>
                  </td>
                  <td className="mono" style={{ color: "var(--sell)" }}>
                    {q ? q.bid : "—"}
                  </td>
                  <td className="mono" style={{ color: "var(--buy)" }}>
                    {q ? q.ask : "—"}
                  </td>
                  <td className="mono" style={{ color: "var(--text-2)" }}>
                    {q ? q.spread_pips : "—"}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}
