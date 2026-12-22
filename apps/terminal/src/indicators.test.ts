import { describe, expect, it } from "vitest";
import { computeEma, computeMacd, computeRsi, computeSma, type OhlcBar } from "./indicators";

const sampleBars: OhlcBar[] = Array.from({ length: 60 }, (_, idx) => {
  const base = 1.08 + idx * 0.0005 + Math.sin(idx / 3) * 0.001;
  return {
    time: 1700000000 + idx * 60,
    open: base,
    high: base + 0.0008,
    low: base - 0.0007,
    close: base + 0.0003,
  };
});

describe("Technical indicators", () => {
  it("computes SMA(20) and EMA(50) cleanly", () => {
    const sma = computeSma(sampleBars, 20);
    const ema = computeEma(sampleBars, 50);
    expect(sma.length).toBe(41);
    expect(ema.length).toBe(11);
  });

  it("computes bounded RSI(14) in [0, 100]", () => {
    const rsi = computeRsi(sampleBars, 14);
    expect(rsi.length).toBeGreaterThan(30);
    for (const pt of rsi) {
      expect(pt.value).toBeGreaterThanOrEqual(0);
      expect(pt.value).toBeLessThanOrEqual(100);
    }
  });

  it("computes MACD series with signal and histogram", () => {
    const macd = computeMacd(sampleBars);
    expect(macd.length).toBeGreaterThan(10);
    const last = macd[macd.length - 1];
    expect(last.histogram).toBeCloseTo(last.macd - last.signal, 5);
  });
});
