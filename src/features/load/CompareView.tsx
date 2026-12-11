import { For, Show } from "solid-js";
import { fmtBytes, fmtDateTime, fmtDuration, fmtMs, fmtNum } from "../../lib/format";
import { compareMetrics, deltaClass, fmtDelta, fmtPct, pctChange, type MetricRow } from "../../lib/loadHelpers";
import type { RunMeta } from "../../types";
import { CompareCharts } from "./Charts";
import "./load.css";

function fmtVal(kind: MetricRow["kind"], v: number): string {
  switch (kind) {
    case "ms": return fmtMs(v);
    case "bytes": return fmtBytes(v);
    case "secs": return fmtDuration(v);
    case "rate": return v.toFixed(1);
    default: return fmtNum(v);
  }
}
function fmtAbs(kind: MetricRow["kind"], d: number): string {
  switch (kind) {
    case "ms": return `${fmtDelta(d, 1)} ms`;
    case "bytes": return `${d > 0 ? "+" : d < 0 ? "-" : ""}${fmtBytes(Math.abs(d))}`;
    case "secs": return `${fmtDelta(d, 1)} s`;
    case "rate": return fmtDelta(d, 1);
    default: return fmtDelta(d);
  }
}

export function CompareView(p: { a: RunMeta; b: RunMeta; onBack: () => void }) {
  const sa = () => p.a.summary!.summary, sb = () => p.b.summary!.summary;
  const rows = () => compareMetrics(sa(), sb());
  const filesLabel = (m: RunMeta) => { const f = m.settings.config.files; return f ? `${f.dir} (${f.perCall}/call${f.recursive ? ", recursive" : ""})` : "none"; };
  const seed = (m: RunMeta) => String(m.summary?.seed ?? m.settings.config.files?.seed ?? "n/a");
  const setting = (label: string, f: (m: RunMeta) => string) => ({ label, a: f(p.a), b: f(p.b) });
  const settings = () => [
    setting("Total calls (N)", (m) => fmtNum(m.settings.config.total)),
    setting("Concurrency (C)", (m) => String(m.settings.config.concurrency)),
    setting("Files", filesLabel),
    setting("Seed", seed),
    setting("Target", (m) => `${m.settings.target.method} ${m.settings.target.url}`),
    setting("Started", (m) => fmtDateTime(m.startedAt)),
  ];
  return (
    <div class="col" style={{ gap: "12px" }}>
      <div class="row"><button class="btn" onClick={p.onBack}>← All runs</button><h3>Compare runs</h3></div>
      <div class="panel" style={{ padding: "10px 12px", overflow: "auto" }}>
        <table class="table selectable">
          <thead><tr><th>Setting</th><th>A: {p.a.name ?? p.a.id.slice(0, 8)}</th><th>B: {p.b.name ?? p.b.id.slice(0, 8)}</th></tr></thead>
          <tbody><For each={settings()}>{(s) => <tr><td class="muted">{s.label}</td><td class="mono">{s.a}</td><td class="mono">{s.b}</td></tr>}</For></tbody>
        </table>
      </div>
      <div class="panel" style={{ padding: "10px 12px", overflow: "auto" }}>
        <table class="table">
          <thead><tr><th>Metric</th><th>A</th><th>B</th><th>Change</th><th>%</th></tr></thead>
          <tbody>
            <For each={rows()}>{(r) => {
              const cls = () => deltaClass(r.a, r.b, r.better);
              return (
                <tr>
                  <td>{r.label}</td><td class="mono">{fmtVal(r.kind, r.a)}</td><td class="mono">{fmtVal(r.kind, r.b)}</td>
                  <td class={`mono delta ${cls()}`}>{fmtAbs(r.kind, r.b - r.a)}</td>
                  <td class={`mono delta ${cls()}`}>{fmtPct(pctChange(r.a, r.b))}</td>
                </tr>
              );
            }}</For>
          </tbody>
        </table>
        <div class="muted" style={{ "font-size": "11px", "margin-top": "6px" }}>Green = better (lower latency / fewer errors, higher throughput), red = worse. Change is B minus A.</div>
      </div>
      <Show when={sa().series.length || sb().series.length}>
        <CompareCharts a={sa().series} b={sb().series} />
      </Show>
    </div>
  );
}
