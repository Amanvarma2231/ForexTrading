export interface IndicatorPoint {
  time: number;
  value: number;
}

export interface MacdPoint {
  time: number;
  macd: number;
  signal: number;
  histogram: number;
}

export interface OhlcBar {
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
}

export function computeSma(bars: OhlcBar[], period = 20): IndicatorPoint[] {
  if (bars.length < period) return [];
  const out: IndicatorPoint[] = [];
  let sum = 0;
  for (let i = 0; i < bars.length; i++) {
    sum += bars[i].close;
    if (i >= period) sum -= bars[i - period].close;
    if (i >= period - 1) {
      out.push({ time: bars[i].time, value: Number((sum / period).toFixed(5)) });
    }
  }
  return out;
}

export function computeEma(bars: OhlcBar[], period = 50): IndicatorPoint[] {
  if (bars.length < period) return [];
  const k = 2 / (period + 1);
  let ema =
    bars.slice(0, period).reduce((acc, b) => acc + b.close, 0) / period;
  const out: IndicatorPoint[] = [
    { time: bars[period - 1].time, value: Number(ema.toFixed(5)) },
  ];
  for (let i = period; i < bars.length; i++) {
    ema = bars[i].close * k + ema * (1 - k);
    out.push({ time: bars[i].time, value: Number(ema.toFixed(5)) });
  }
  return out;
}

export function computeRsi(bars: OhlcBar[], period = 14): IndicatorPoint[] {
  if (bars.length <= period) return [];
  let gains = 0;
  let losses = 0;
  for (let i = 1; i <= period; i++) {
    const diff = bars[i].close - bars[i - 1].close;
    if (diff >= 0) gains += diff;
    else losses -= diff;
  }
  let avgGain = gains / period;
  let avgLoss = losses / period;
  const out: IndicatorPoint[] = [];

  const pushRsi = (time: number) => {
    const rs = avgLoss === 0 ? 100 : avgGain / avgLoss;
    const rsi = avgLoss === 0 ? 100 : 100 - 100 / (1 + rs);
    out.push({ time, value: Number(rsi.toFixed(2)) });
  };

  pushRsi(bars[period].time);
  for (let i = period + 1; i < bars.length; i++) {
    const diff = bars[i].close - bars[i - 1].close;
    const gain = diff > 0 ? diff : 0;
    const loss = diff < 0 ? -diff : 0;
    avgGain = (avgGain * (period - 1) + gain) / period;
    avgLoss = (avgLoss * (period - 1) + loss) / period;
    pushRsi(bars[i].time);
  }
  return out;
}

export function computeMacd(
  bars: OhlcBar[],
  fast = 12,
  slow = 26,
  signalPeriod = 9,
): MacdPoint[] {
  if (bars.length < slow + signalPeriod) return [];
  const emaFast = computeEma(bars, fast);
  const emaSlow = computeEma(bars, slow);
  const fastMap = new Map(emaFast.map((p) => [p.time, p.value]));
  const macdLine: IndicatorPoint[] = [];
  for (const s of emaSlow) {
    const f = fastMap.get(s.time);
    if (f !== undefined) {
      macdLine.push({ time: s.time, value: f - s.value });
    }
  }
  if (macdLine.length < signalPeriod) return [];

  const k = 2 / (signalPeriod + 1);
  let signal =
    macdLine.slice(0, signalPeriod).reduce((a, p) => a + p.value, 0) /
    signalPeriod;
  const out: MacdPoint[] = [];
  for (let i = signalPeriod - 1; i < macdLine.length; i++) {
    if (i > signalPeriod - 1) {
      signal = macdLine[i].value * k + signal * (1 - k);
    }
    const macd = macdLine[i].value;
    out.push({
      time: macdLine[i].time,
      macd: Number(macd.toFixed(6)),
      signal: Number(signal.toFixed(6)),
      histogram: Number((macd - signal).toFixed(6)),
    });
  }
  return out;
}
