// Hand-rolled canvas line charts (no chart library). Colors come from CSS variables.
import { createEffect, createSignal, For, onCleanup, onMount } from "solid-js";
import type { SeriesPoint } from "../../types";

export interface ChartLine { label: string; color: string /* CSS custom property, e.g. --accent */; points: [number, number][]; dashed?: boolean }

function niceMax(v: number): number {
  if (v <= 0) return 1;
  const p = Math.pow(10, Math.floor(Math.log10(v)));
  const n = v / p;
  return (n <= 1 ? 1 : n <= 2 ? 2 : n <= 5 ? 5 : 10) * p;
}
const fmtTick = (v: number) => (v >= 1000 ? `${(v / 1000).toFixed(v >= 10000 ? 0 : 1)}k` : v < 10 && v % 1 ? v.toFixed(1) : String(Math.round(v)));

export function LineChart(p: { title: string; unit: string; lines: () => ChartLine[]; height?: number }) {
  let canvas!: HTMLCanvasElement;
  let wrap!: HTMLDivElement;
  const [size, setSize] = createSignal({ w: 300, h: p.height ?? 150 });
  const h = () => p.height ?? 150;
  onMount(() => {
    const ro = new ResizeObserver(() => setSize({ w: Math.max(120, wrap.clientWidth), h: h() }));
    ro.observe(wrap);
    setSize({ w: Math.max(120, wrap.clientWidth), h: h() });
    onCleanup(() => ro.disconnect());
  });
  createEffect(() => {
    const { w, h: ht } = size();
    const lines = p.lines();
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(w * dpr); canvas.height = Math.round(ht * dpr);
    canvas.style.width = `${w}px`; canvas.style.height = `${ht}px`;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, ht);
    const cs = getComputedStyle(canvas);
    const col = (n: string) => cs.getPropertyValue(n).trim() || "#888";
    const grid = col("--border"), muted = col("--muted");
    const L = 38, R = 8, T = 6, B = 18;
    const pw = w - L - R, ph = ht - T - B;
    let xMax = 0, yMax = 0;
    for (const l of lines) for (const [x, y] of l.points) { if (x > xMax) xMax = x; if (y > yMax) yMax = y; }
    yMax = niceMax(yMax); if (xMax <= 0) xMax = 1;
    ctx.font = `10px ${col("--sans")}`; ctx.fillStyle = muted; ctx.strokeStyle = grid; ctx.lineWidth = 1;
    ctx.textAlign = "right"; ctx.textBaseline = "middle";
    for (let i = 0; i <= 4; i++) {
      const y = T + ph - (ph * i) / 4;
      ctx.beginPath(); ctx.moveTo(L, Math.round(y) + 0.5); ctx.lineTo(L + pw, Math.round(y) + 0.5); ctx.stroke();
      ctx.fillText(fmtTick((yMax * i) / 4), L - 4, y);
    }
    ctx.textAlign = "center"; ctx.textBaseline = "top";
    for (let i = 0; i <= 4; i++) ctx.fillText(`${Math.round((xMax * i) / 4)}s`, L + (pw * i) / 4, T + ph + 4);
    for (const l of lines) {
      if (!l.points.length) continue;
      ctx.strokeStyle = col(l.color); ctx.lineWidth = 1.6; ctx.setLineDash(l.dashed ? [5, 3] : []);
      ctx.beginPath();
      l.points.forEach(([x, y], i) => {
        const px = L + (x / xMax) * pw, py = T + ph - (y / yMax) * ph;
        if (i === 0) ctx.moveTo(px, py); else ctx.lineTo(px, py);
      });
      ctx.stroke();
    }
    ctx.setLineDash([]);
  });
  return (
    <div class="panel" style={{ padding: "8px 10px", "min-width": 0 }}>
      <div class="row" style={{ "margin-bottom": "4px" }}>
        <strong style={{ "font-size": "12px" }}>{p.title}</strong><span class="muted">({p.unit})</span><div class="grow" />
        <For each={p.lines()}>{(l) => <span class="row muted" style={{ gap: "4px", "font-size": "11px" }}><i style={{ width: "10px", height: "3px", background: `var(${l.color})`, display: "inline-block" }} />{l.label}</span>}</For>
      </div>
      <div ref={wrap} style={{ width: "100%" }}><canvas ref={canvas} role="img" aria-label={`${p.title} chart`} /></div>
    </div>
  );
}

const pts = (s: SeriesPoint[], f: (p: SeriesPoint) => number): [number, number][] => s.map((p) => [p.t, f(p)]);

/** Requests/second and latency (avg + p95) charts for one run. */
export function RunCharts(p: { series: () => SeriesPoint[] }) {
  return (
    <div class="charts-grid">
      <LineChart title="Requests / second" unit="req/s" lines={() => [{ label: "rps", color: "--accent", points: pts(p.series(), (x) => x.rps) }]} />
      <LineChart title="Latency" unit="ms" lines={() => [
        { label: "avg", color: "--info", points: pts(p.series(), (x) => x.avgMs) },
        { label: "p95", color: "--amber", points: pts(p.series(), (x) => x.p95Ms) },
      ]} />
    </div>
  );
}

/** Overlay of two runs (A solid, B dashed-accent). */
export function CompareCharts(p: { a: SeriesPoint[]; b: SeriesPoint[] }) {
  return (
    <div class="charts-grid">
      <LineChart title="Requests / second" unit="req/s" lines={() => [
        { label: "A", color: "--accent", points: pts(p.a, (x) => x.rps) },
        { label: "B", color: "--amber", points: pts(p.b, (x) => x.rps) },
      ]} />
      <LineChart title="Latency p95" unit="ms" lines={() => [
        { label: "A", color: "--accent", points: pts(p.a, (x) => x.p95Ms) },
        { label: "B", color: "--amber", points: pts(p.b, (x) => x.p95Ms) },
      ]} />
    </div>
  );
}
