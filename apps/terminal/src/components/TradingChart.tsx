import { useEffect, useRef } from "react";
import {
  ColorType,
  createChart,
  LineStyle,
  type IChartApi,
  type IPriceLine,
  type ISeriesApi,
  type UTCTimestamp,
} from "lightweight-charts";
import {
  computeEma,
  computeMacd,
  computeRsi,
  computeSma,
  type OhlcBar,
} from "../indicators";
import { type TimeframeCode, useTerminalStore } from "../store";

const TIMEFRAMES: TimeframeCode[] = ["M1", "M5", "M15", "M30", "H1", "H4", "D1"];

export function TradingChart() {
  const selectedSymbol = useTerminalStore((s) => s.selectedSymbol);
  const timeframe = useTerminalStore((s) => s.timeframe);
  const setTimeframe = useTerminalStore((s) => s.setTimeframe);
  const candles = useTerminalStore((s) => s.candles);
  const positions = useTerminalStore((s) => s.positions);
  const orders = useTerminalStore((s) => s.orders);
  const quote = useTerminalStore((s) => s.quotes[s.selectedSymbol]);
  const indicators = useTerminalStore((s) => s.indicators);
  const toggleIndicator = useTerminalStore((s) => s.toggleIndicator);

  const mainContainerRef = useRef<HTMLDivElement | null>(null);
  const oscContainerRef = useRef<HTMLDivElement | null>(null);
  const mainChartRef = useRef<IChartApi | null>(null);
  const oscChartRef = useRef<IChartApi | null>(null);
  const candleSeriesRef = useRef<ISeriesApi<"Candlestick"> | null>(null);
  const smaSeriesRef = useRef<ISeriesApi<"Line"> | null>(null);
  const emaSeriesRef = useRef<ISeriesApi<"Line"> | null>(null);
  const priceLinesRef = useRef<IPriceLine[]>([]);

  const showOscillator = indicators.rsi14 || indicators.macd;

  useEffect(() => {
    const el = mainContainerRef.current;
    if (!el) return;

    const chart = createChart(el, {
      layout: {
        background: { type: ColorType.Solid, color: "#0f1622" },
        textColor: "#94a3b8",
      },
      grid: {
        vertLines: { color: "rgba(36, 50, 74, 0.35)" },
        horzLines: { color: "rgba(36, 50, 74, 0.35)" },
      },
      crosshair: { mode: 0 },
      rightPriceScale: { borderColor: "#24324a" },
      timeScale: { borderColor: "#24324a", timeVisible: true, secondsVisible: false },
      autoSize: true,
    });

    const candleSeries = chart.addCandlestickSeries({
      upColor: "#10b981",
      downColor: "#ef4444",
      borderVisible: false,
      wickUpColor: "#10b981",
      wickDownColor: "#ef4444",
      priceFormat: {
        type: "price",
        precision: selectedSymbol.includes("JPY") ? 3 : selectedSymbol.includes("XAU") ? 2 : 5,
        minMove: selectedSymbol.includes("JPY") ? 0.001 : selectedSymbol.includes("XAU") ? 0.01 : 0.00001,
      },
    });

    const smaSeries = chart.addLineSeries({
      color: "#38bdf8",
      lineWidth: 2,
      title: "SMA 20",
    });

    const emaSeries = chart.addLineSeries({
      color: "#f59e0b",
      lineWidth: 2,
      title: "EMA 50",
    });

    mainChartRef.current = chart;
    candleSeriesRef.current = candleSeries;
    smaSeriesRef.current = smaSeries;
    emaSeriesRef.current = emaSeries;

    return () => {
      chart.remove();
      mainChartRef.current = null;
      candleSeriesRef.current = null;
    };
  }, [selectedSymbol]);

  useEffect(() => {
    if (!candleSeriesRef.current || candles.length === 0) return;

    const bars: OhlcBar[] = candles.map((c) => ({
      time: c.time,
      open: Number(c.open),
      high: Number(c.high),
      low: Number(c.low),
      close: Number(c.close),
    }));

    candleSeriesRef.current.setData(
      bars.map((b) => ({ ...b, time: b.time as UTCTimestamp })),
    );

    if (smaSeriesRef.current) {
      smaSeriesRef.current.setData(
        indicators.sma20
          ? computeSma(bars, 20).map((p) => ({
              time: p.time as UTCTimestamp,
              value: p.value,
            }))
          : [],
      );
    }

    if (emaSeriesRef.current) {
      emaSeriesRef.current.setData(
        indicators.ema50
          ? computeEma(bars, 50).map((p) => ({
              time: p.time as UTCTimestamp,
              value: p.value,
            }))
          : [],
      );
    }
  }, [candles, indicators.sma20, indicators.ema50]);

  // Live tick update on the active candle
  useEffect(() => {
    if (!candleSeriesRef.current || !quote || candles.length === 0) return;
    const last = candles[candles.length - 1];
    const mid = (Number(quote.bid) + Number(quote.ask)) / 2;
    candleSeriesRef.current.update({
      time: last.time as UTCTimestamp,
      open: Number(last.open),
      high: Math.max(Number(last.high), mid),
      low: Math.min(Number(last.low), mid),
      close: mid,
    });
  }, [quote, candles]);

  // Render Entry, SL, TP, and Pending Order price lines on the active symbol chart
  useEffect(() => {
    const series = candleSeriesRef.current;
    if (!series) return;
    for (const ln of priceLinesRef.current) {
      series.removePriceLine(ln);
    }
    priceLinesRef.current = [];

    for (const pos of positions.filter((p) => p.symbol === selectedSymbol)) {
      priceLinesRef.current.push(
        series.createPriceLine({
          price: Number(pos.open_price),
          color: pos.side === "buy" ? "#10b981" : "#ef4444",
          lineWidth: 2,
          lineStyle: LineStyle.Solid,
          axisLabelVisible: true,
          title: `${pos.side.toUpperCase()} ${pos.volume}`,
        }),
      );
      if (pos.stop_loss) {
        priceLinesRef.current.push(
          series.createPriceLine({
            price: Number(pos.stop_loss),
            color: "#f59e0b",
            lineWidth: 1,
            lineStyle: LineStyle.Dashed,
            axisLabelVisible: true,
            title: "SL",
          }),
        );
      }
      if (pos.take_profit) {
        priceLinesRef.current.push(
          series.createPriceLine({
            price: Number(pos.take_profit),
            color: "#38bdf8",
            lineWidth: 1,
            lineStyle: LineStyle.Dashed,
            axisLabelVisible: true,
            title: "TP",
          }),
        );
      }
    }

    for (const ord of orders.filter(
      (o) =>
        o.symbol === selectedSymbol &&
        ["accepted", "sent"].includes(o.status) &&
        (o.limit_price || o.stop_price),
    )) {
      const px = Number(ord.limit_price || ord.stop_price);
      priceLinesRef.current.push(
        series.createPriceLine({
          price: px,
          color: "#a78bfa",
          lineWidth: 1,
          lineStyle: LineStyle.Dotted,
          axisLabelVisible: true,
          title: `${ord.type.toUpperCase()} ${ord.volume}`,
        }),
      );
    }
  }, [positions, orders, selectedSymbol]);

  // Oscillator sub-chart (RSI / MACD)
  useEffect(() => {
    const el = oscContainerRef.current;
    if (!el || !showOscillator) return;

    const chart = createChart(el, {
      layout: {
        background: { type: ColorType.Solid, color: "#0b111c" },
        textColor: "#94a3b8",
      },
      grid: {
        vertLines: { color: "rgba(36, 50, 74, 0.25)" },
        horzLines: { color: "rgba(36, 50, 74, 0.25)" },
      },
      rightPriceScale: { borderColor: "#24324a" },
      timeScale: { borderColor: "#24324a", timeVisible: true },
      autoSize: true,
    });
    oscChartRef.current = chart;

    const bars: OhlcBar[] = candles.map((c) => ({
      time: c.time,
      open: Number(c.open),
      high: Number(c.high),
      low: Number(c.low),
      close: Number(c.close),
    }));

    if (indicators.rsi14) {
      const rsiSeries = chart.addLineSeries({
        color: "#c084fc",
        lineWidth: 2,
        title: "RSI(14)",
      });
      rsiSeries.setData(
        computeRsi(bars, 14).map((p) => ({
          time: p.time as UTCTimestamp,
          value: p.value,
        })),
      );
    }

    if (indicators.macd) {
      const macdPts = computeMacd(bars);
      const hist = chart.addHistogramSeries({ title: "MACD Hist" });
      const macdLine = chart.addLineSeries({ color: "#38bdf8", lineWidth: 1, title: "MACD" });
      const sigLine = chart.addLineSeries({ color: "#fb923c", lineWidth: 1, title: "Signal" });
      hist.setData(
        macdPts.map((p) => ({
          time: p.time as UTCTimestamp,
          value: p.histogram,
          color: p.histogram >= 0 ? "rgba(16,185,129,0.55)" : "rgba(239,68,68,0.55)",
        })),
      );
      macdLine.setData(macdPts.map((p) => ({ time: p.time as UTCTimestamp, value: p.macd })));
      sigLine.setData(macdPts.map((p) => ({ time: p.time as UTCTimestamp, value: p.signal })));
    }

    return () => {
      chart.remove();
      oscChartRef.current = null;
    };
  }, [candles, indicators.rsi14, indicators.macd, showOscillator]);

  return (
    <div className="panel">
      <div className="panel-header" style={{ flexWrap: "wrap", gap: 8 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
          <span style={{ fontSize: 14 }}>{selectedSymbol}</span>
          {quote && (
            <span className="mono" style={{ fontSize: 12, color: "var(--text-2)" }}>
              Bid <strong style={{ color: "var(--sell)" }}>{quote.bid}</strong> / Ask{" "}
              <strong style={{ color: "var(--buy)" }}>{quote.ask}</strong>
              <span style={{ marginLeft: 8, color: "var(--text-3)" }}>
                LP: {quote.lp_id}
              </span>
            </span>
          )}
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 4, flexWrap: "wrap" }}>
          {TIMEFRAMES.map((tf) => (
            <button
              key={tf}
              className="btn"
              onClick={() => setTimeframe(tf)}
              style={{
                padding: "2px 7px",
                fontSize: 11,
                borderColor: timeframe === tf ? "var(--accent)" : undefined,
                background: timeframe === tf ? "rgba(56,189,248,0.18)" : undefined,
              }}
            >
              {tf}
            </button>
          ))}
          <span style={{ width: 1, height: 16, background: "var(--border)", margin: "0 4px" }} />
          {(
            [
              ["sma20", "MA"],
              ["ema50", "EMA"],
              ["rsi14", "RSI"],
              ["macd", "MACD"],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              className="btn"
              onClick={() => toggleIndicator(key)}
              style={{
                padding: "2px 7px",
                fontSize: 11,
                borderColor: indicators[key] ? "var(--buy)" : undefined,
                color: indicators[key] ? "var(--buy)" : "var(--text-2)",
              }}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      <div
        className="panel-body"
        style={{ display: "flex", flexDirection: "column", overflow: "hidden" }}
      >
        <div ref={mainContainerRef} style={{ flex: showOscillator ? 3 : 1, minHeight: 180 }} />
        {showOscillator && (
          <div
            ref={oscContainerRef}
            style={{
              flex: 1,
              minHeight: 110,
              borderTop: "1px solid var(--border)",
            }}
          />
        )}
      </div>
    </div>
  );
}
