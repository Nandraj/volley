// Pure helpers for the load-test UI (validated by loadHelpers.test.ts).
import type { LogLine, RunMeta, Snapshot, SeriesPoint } from "../types";

/** Strict positive integer ("12" -> 12; "", "0", "1.5", "-3", "1e3" -> null). */
export function parsePosInt(s: string): number | null {
  const t = s.trim();
  if (!/^\d{1,15}$/.test(t)) return null;
  const n = Number(t);
  return n > 0 ? n : null;
}
/** Non-negative integer; blank means "not set" (undefined), garbage means null. */
export function parseOptInt(s: string, allowZero = false): number | null | undefined {
  const t = s.trim();
  if (t === "") return undefined;
  if (!/^\d{1,15}$/.test(t)) return null;
  const n = Number(t);
  return n === 0 && !allowZero ? null : n;
}
export function parseOptFloat(s: string): number | null | undefined {
  const t = s.trim();
  if (t === "") return undefined;
  if (!/^\d+(\.\d+)?$/.test(t)) return null;
  return Number(t);
}

export interface RunErrors { total?: string; concurrency?: string }
/** 1 <= C <= N, both positive integers. */
export function validateRun(total: number | null, concurrency: number | null): RunErrors {
  const e: RunErrors = {};
  if (total == null) e.total = "Enter a whole number of at least 1.";
  if (concurrency == null) e.concurrency = "Enter a whole number of at least 1.";
  else if (total != null && concurrency > total) e.concurrency = "Concurrent calls cannot exceed total calls.";
  return e;
}

/** "jpg, .PNG;gif" -> ["jpg","png","gif"] */
export function parseExtensions(s: string): string[] {
  const out: string[] = [];
  for (const raw of s.split(/[\s,;]+/)) {
    const e = raw.trim().replace(/^\*?\./, "").toLowerCase();
    if (e && !out.includes(e)) out.push(e);
  }
  return out;
}

// ---- log filtering ----
export type LogFilter = "all" | "2xx" | "4xx" | "5xx" | "errors";
export function lineMatchesFilter(l: LogLine, f: LogFilter): boolean {
  switch (f) {
    case "all": return true;
    case "2xx": return l.status != null && l.status >= 200 && l.status < 300;
    case "4xx": return l.status != null && l.status >= 400 && l.status < 500;
    case "5xx": return l.status != null && l.status >= 500;
    case "errors": return l.event === "error" || (l.status != null && l.status >= 400);
  }
}
export function lineMatchesSearch(l: LogLine, q: string): boolean {
  if (!q) return true;
  return (
    (l.file?.toLowerCase().includes(q) ?? false) ||
    (l.message?.toLowerCase().includes(q) ?? false) ||
    (l.callNo != null && String(l.callNo).includes(q)) ||
    (l.status != null && String(l.status).includes(q))
  );
}
export function filterLog(lines: LogLine[], f: LogFilter, search: string): LogLine[] {
  const q = search.trim().toLowerCase();
  if (f === "all" && !q) return lines;
  return lines.filter((l) => lineMatchesFilter(l, f) && lineMatchesSearch(l, q));
}
/** Append keeping only the newest `cap` items. */
export function appendCapped<T>(arr: T[], add: T[], cap: number): T[] {
  if (!add.length) return arr;
  const all = arr.length + add.length <= cap ? arr.concat(add) : arr.concat(add).slice(-cap);
  return all;
}

export const EVENT_LABEL: Record<LogLine["event"], string> = {
  login: "login", file: "file picked", start: "request started", response: "response received", retry: "retry", error: "error", info: "info",
};
export const EVENT_ICON: Record<LogLine["event"], string> = {
  login: "🔑", file: "📄", start: "▶", response: "◀", retry: "↻", error: "✖", info: "ℹ",
};

// ---- compare math ----
export function delta(a: number, b: number): number { return b - a; }
/** Percent change from a to b; null when a is 0 (undefined). */
export function pctChange(a: number, b: number): number | null {
  if (a === 0) return b === 0 ? 0 : null;
  return ((b - a) / Math.abs(a)) * 100;
}
export type Better = "lower" | "higher" | "none";
export function deltaClass(a: number, b: number, better: Better): "good" | "bad" | "flat" {
  if (a === b || better === "none") return "flat";
  const up = b > a;
  return (better === "higher") === up ? "good" : "bad";
}
export function fmtPct(p: number | null): string {
  if (p == null) return "n/a";
  return `${p > 0 ? "+" : ""}${p.toFixed(Math.abs(p) < 10 ? 1 : 0)}%`;
}
export function fmtDelta(d: number, digits = 0): string {
  const s = Math.abs(d) >= 1000 && digits === 0 ? Math.round(d).toLocaleString("en-US") : d.toFixed(digits);
  return d > 0 ? `+${s}` : s;
}

export interface MetricRow { label: string; a: number; b: number; better: Better; kind: "num" | "ms" | "bytes" | "secs" | "rate"; }
export function compareMetrics(a: Snapshot, b: Snapshot): MetricRow[] {
  const m = (label: string, x: number, y: number, better: Better, kind: MetricRow["kind"] = "num"): MetricRow => ({ label, a: x, b: y, better, kind });
  const failures = (s: Snapshot) => s.failed;
  return [
    m("Completed", a.completed, b.completed, "higher"),
    m("Failures", failures(a), failures(b), "lower"),
    m("2xx", a.c2xx, b.c2xx, "higher"),
    m("3xx", a.c3xx, b.c3xx, "none"),
    m("4xx", a.c4xx, b.c4xx, "lower"),
    m("5xx", a.c5xx, b.c5xx, "lower"),
    m("Network errors", a.networkErrors, b.networkErrors, "lower"),
    m("Timeouts", a.timeouts, b.timeouts, "lower"),
    m("Requests/sec (avg)", a.rpsAvg, b.rpsAvg, "higher", "rate"),
    m("Latency min", a.latency.min, b.latency.min, "lower", "ms"),
    m("Latency avg", a.latency.avg, b.latency.avg, "lower", "ms"),
    m("Latency p50", a.latency.p50, b.latency.p50, "lower", "ms"),
    m("Latency p90", a.latency.p90, b.latency.p90, "lower", "ms"),
    m("Latency p95", a.latency.p95, b.latency.p95, "lower", "ms"),
    m("Latency p99", a.latency.p99, b.latency.p99, "lower", "ms"),
    m("Latency max", a.latency.max, b.latency.max, "lower", "ms"),
    m("Elapsed", a.elapsedSecs, b.elapsedSecs, "lower", "secs"),
    m("Bytes received", a.bytes, b.bytes, "none", "bytes"),
  ];
}

export function emptySnapshot(total = 0): Snapshot {
  return {
    total, queued: total, inFlight: 0, peakInFlight: 0, completed: 0, remaining: total, succeeded: 0, failed: 0,
    filesProcessed: 0, filesSucceeded: 0, filesFailed: 0, c2xx: 0, c3xx: 0, c4xx: 0, c5xx: 0, codes: {},
    networkErrors: 0, timeouts: 0, fileErrors: 0, authRetries: 0, bytes: 0, rpsNow: 0, rpsAvg: 0, elapsedSecs: 0,
    etaSecs: null, latency: { min: 0, avg: 0, p50: 0, p90: 0, p95: 0, p99: 0, max: 0 }, series: [],
  };
}

export function sortedCodes(codes: Record<string, number>): [number, number][] {
  return Object.entries(codes).map(([k, v]) => [Number(k), v] as [number, number]).sort((x, y) => x[0] - y[0]);
}

export type StateKey = RunMeta["state"] | "paused";
export function stateLabel(s: StateKey): string {
  switch (s) {
    case "running": return "Running";
    case "paused": return "Paused";
    case "completed": return "Completed";
    case "stopped": return "Stopped";
    case "error_rate": return "Stopped: error rate";
    case "interrupted": return "Interrupted";
  }
}
export function stateTone(s: StateKey): "ok" | "warn" | "err" | "info" {
  return s === "completed" ? "ok" : s === "running" ? "info" : s === "paused" || s === "stopped" || s === "interrupted" ? "warn" : "err";
}
export function lastNonEmpty(prev: SeriesPoint[], next: SeriesPoint[]): SeriesPoint[] { return next.length ? next : prev; }
export function truncate(s: string, n: number): string { return s.length > n ? `${s.slice(0, n)}…` : s; }
