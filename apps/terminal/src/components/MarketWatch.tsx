import { useEffect, useRef, useState } from "react";
import { AlertTriangle, Search, Star } from "lucide-react";
import { useTerminalStore } from "../store";

type Category = "all" | "favs" | "majors" | "crosses" | "metals" | "inr";

const MAJORS = new Set(["EURUSD", "GBPUSD", "USDJPY", "USDCHF", "USDCAD", "AUDUSD", "NZDUSD"]);
const METALS = new Set(["XAUUSD", "XAGUSD"]);

export function MarketWatch() {
  const instruments = useTerminalStore((s) => s.instruments);
  const quotes = useTerminalStore((s) => s.quotes);
  const selectedSymbol = useTerminalStore((s) => s.selectedSymbol);
  const setSelectedSymbol = useTerminalStore((s) => s.setSelectedSymbol);
  const favourites = useTerminalStore((s) => s.favourites);
  const toggleFavourite = useTerminalStore((s) => s.toggleFavourite);

  const [category, setCategory] = useState<Category>("all");
  const [search, setSearch] = useState("");
  const prevBidRef = useRef<Record<string, number>>({});
  const [flashDir, setFlashDir] = useState<Record<string, "up" | "down">>({});

  useEffect(() => {
    const nextFlash: Record<string, "up" | "down"> = {};
    for (const [sym, q] of Object.entries(quotes)) {
      const bidNum = Number(q.bid);
      const prev = prevBidRef.current[sym];
      if (prev !== undefined && bidNum !== prev) {
        nextFlash[sym] = bidNum > prev ? "up" : "down";
      }
      prevBidRef.current[sym] = bidNum;
    }
    if (Object.keys(nextFlash).length > 0) {
      setFlashDir((f) => ({ ...f, ...nextFlash }));
    }
  }, [quotes]);

  const query = search.trim().toUpperCase();
  const visible = instruments.filter((inst) => {
    if (query && !inst.symbol.includes(query) && !inst.description.toUpperCase().includes(query)) {
      return false;
    }
    if (category === "favs") return favourites.includes(inst.symbol);
    if (category === "majors") return MAJORS.has(inst.symbol);
    if (category === "metals") return METALS.has(inst.symbol);
    if (category === "inr") return inst.symbol.endsWith("INR");
    if (category === "crosses") {
      return !MAJORS.has(inst.symbol) && !METALS.has(inst.symbol) && !inst.symbol.endsWith("INR");
    }
    return true;
  });

  return (
    <div className="panel">
      <div className="panel-header" style={{ flexDirection: "column", alignItems: "stretch", gap: 6 }}>
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
          <span>Market Watch ({visible.length})</span>
          <div style={{ position: "relative", width: 125 }}>
            <Search
              size={11}
              style={{ position: "absolute", left: 7, top: "50%", transform: "translateY(-50%)", color: "var(--text-3)" }}
            />
            <input
              className="input"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Filter pair..."
              style={{ padding: "3px 6px 3px 22px", fontSize: 11 }}
            />
          </div>
        </div>
        <div style={{ display: "flex", gap: 3, flexWrap: "wrap" }}>
          {(
            [
              ["all", "All"],
              ["favs", "★"],
              ["majors", "Majors"],
              ["crosses", "Crosses"],
              ["metals", "Metals"],
              ["inr", "INR"],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              className="btn"
              onClick={() => setCategory(key)}
              style={{
                padding: "2px 6px",
                fontSize: 10,
                borderColor: category === key ? "var(--accent)" : undefined,
                background: category === key ? "rgba(56,189,248,0.16)" : undefined,
              }}
            >
              {label}
            </button>
          ))}
        </div>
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
              const dir = flashDir[inst.symbol];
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
                      ? "rgba(56, 189, 248, 0.14)"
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
                  <td
                    className="mono"
                    style={{
                      color: dir === "up" ? "var(--buy)" : dir === "down" ? "var(--sell)" : "var(--text-1)",
                      fontWeight: 600,
                    }}
                  >
                    {q ? q.bid : "—"}
                  </td>
                  <td
                    className="mono"
                    style={{
                      color: dir === "up" ? "var(--buy)" : dir === "down" ? "var(--sell)" : "var(--text-1)",
                      fontWeight: 600,
                    }}
                  >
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
