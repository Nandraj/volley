import { For, Show } from "solid-js";
import type { Snapshot } from "../../types";
import { fmtBytes, fmtDuration, fmtMs, fmtNum, statusClass } from "../../lib/format";
import { sortedCodes } from "../../lib/loadHelpers";

const Stat = (p: { label: string; value: string; hint?: string }) => (
  <div class="stat" title={p.hint}><div class="stat-v">{p.value}</div><div class="stat-l">{p.label}</div></div>
);

export function ProgressStats(p: { s: Snapshot }) {
  const pct = () => (p.s.total ? Math.min(100, (p.s.completed / p.s.total) * 100) : 0);
  return (
    <div class="col" style={{ gap: "8px" }}>
      <div class="row">
        <div class="progress grow" role="progressbar" aria-label="Run progress" aria-valuenow={Math.round(pct())} aria-valuemin={0} aria-valuemax={100}><div style={{ width: `${pct()}%` }} /></div>
        <strong class="mono">{fmtNum(p.s.completed)} / {fmtNum(p.s.total)}</strong>
      </div>
      <div class="stats-grid">
        <Stat label="Queued" value={fmtNum(p.s.queued)} />
        <Stat label="In flight" value={`${fmtNum(p.s.inFlight)} (peak ${fmtNum(p.s.peakInFlight)})`} />
        <Stat label="Completed" value={fmtNum(p.s.completed)} />
        <Stat label="Remaining" value={fmtNum(p.s.remaining)} />
        <Stat label="Files processed" value={fmtNum(p.s.filesProcessed)} />
        <Stat label="Files succeeded" value={fmtNum(p.s.filesSucceeded)} />
        <Stat label="Files failed" value={fmtNum(p.s.filesFailed)} />
        <Stat label="Elapsed" value={fmtDuration(p.s.elapsedSecs)} />
        <Stat label="ETA" value={fmtDuration(p.s.etaSecs)} />
        <Stat label="Req/s now" value={p.s.rpsNow.toFixed(1)} />
        <Stat label="Req/s average" value={p.s.rpsAvg.toFixed(1)} />
        <Stat label="Received" value={fmtBytes(p.s.bytes)} />
      </div>
    </div>
  );
}

export function Counters(p: { s: Snapshot }) {
  const codes = () => sortedCodes(p.s.codes);
  return (
    <div class="col" style={{ gap: "8px" }}>
      <div class="stats-grid">
        <div class="stat"><div class="stat-v"><span class="pill s2">{fmtNum(p.s.c2xx)}</span></div><div class="stat-l">2xx</div></div>
        <div class="stat"><div class="stat-v"><span class="pill s3">{fmtNum(p.s.c3xx)}</span></div><div class="stat-l">3xx</div></div>
        <div class="stat"><div class="stat-v"><span class="pill s4">{fmtNum(p.s.c4xx)}</span></div><div class="stat-l">4xx</div></div>
        <div class="stat"><div class="stat-v"><span class="pill s5">{fmtNum(p.s.c5xx)}</span></div><div class="stat-l">5xx</div></div>
        <Stat label="Network errors" value={fmtNum(p.s.networkErrors)} />
        <Stat label="Timeouts" value={fmtNum(p.s.timeouts)} />
        <Stat label="File errors" value={fmtNum(p.s.fileErrors)} />
        <Stat label="Auth retries" value={fmtNum(p.s.authRetries)} hint="Retries after token refresh" />
      </div>
      <div class="muted" style={{ "font-size": "11px" }}>Auth retries are counted separately: retries after token refresh.</div>
      <div class="row wrap" aria-label="Exact status codes">
        <Show when={codes().length} fallback={<span class="muted">No responses yet.</span>}>
          <For each={codes()}>{([c, n]) => <span class={`pill ${statusClass(c)}`} title={`Status ${c}`}>{c} <span style={{ "font-weight": 400 }}>× {fmtNum(n)}</span></span>}</For>
        </Show>
      </div>
    </div>
  );
}

export function LatencyPanel(p: { s: Snapshot }) {
  const rows = (): [string, number][] => [["min", p.s.latency.min], ["avg", p.s.latency.avg], ["p50", p.s.latency.p50], ["p90", p.s.latency.p90], ["p95", p.s.latency.p95], ["p99", p.s.latency.p99], ["max", p.s.latency.max]];
  return (
    <div class="stats-grid" aria-label="Latency">
      <For each={rows()}>{([k, v]) => <Stat label={`Latency ${k}`} value={fmtMs(v)} />}</For>
    </div>
  );
}
