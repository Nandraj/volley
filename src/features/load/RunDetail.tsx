// Shared run view: used by the live dashboard and by the Runs history.
import { createSignal, Show, type JSX } from "solid-js";
import { Tabs } from "../../ui";
import type { Snapshot, SeriesPoint } from "../../types";
import { stateLabel, stateTone, type StateKey } from "../../lib/loadHelpers";
import { RunCharts } from "./Charts";
import { Counters, LatencyPanel, ProgressStats } from "./Counters";
import { LogPanel } from "./LogPanel";
import { ResultsTable } from "./ResultsTable";
import "./load.css";

export function StateChip(p: { state: StateKey; reason?: string | null }) {
  return <span class={`state-chip ${stateTone(p.state)}`} title={p.reason ?? ""}>{stateLabel(p.state)}</span>;
}

export function RunDetail(p: {
  runId: string;
  snapshot: () => Snapshot;
  series: () => SeriesPoint[];
  state: () => StateKey;
  reason?: () => string | null | undefined;
  seed?: () => number | null | undefined;
  /** true while rows are still being written (refresh the table every second). */
  active: () => boolean;
  /** Show the live log tab (only for the run in memory). */
  live: boolean;
  onRetry?: () => void;
  actions?: JSX.Element;
}) {
  const [tab, setTab] = createSignal<"results" | "log">(p.live ? "log" : "results");
  const canRetry = () => !p.active() && p.snapshot().failed > 0;
  return (
    <div class="col" style={{ gap: "12px" }}>
      <div class="panel col" style={{ padding: "10px 12px" }}>
        <div class="row wrap">
          <StateChip state={p.state()} reason={p.reason?.()} />
          <Show when={p.reason?.()}><span class="muted">{p.reason?.()}</span></Show>
          <Show when={p.seed?.() != null}><span class="muted mono" title="Use this seed to reproduce the file selection">seed {p.seed?.()}</span></Show>
          <div class="grow" />
          {p.actions}
        </div>
        <ProgressStats s={p.snapshot()} />
      </div>
      <div class="charts-grid">
        <div class="panel col" style={{ padding: "10px 12px" }}><strong>Status counters</strong><Counters s={p.snapshot()} /></div>
        <div class="panel col" style={{ padding: "10px 12px" }}><strong>Latency</strong><LatencyPanel s={p.snapshot()} /></div>
      </div>
      <RunCharts series={p.series} />
      <div class="panel col" style={{ padding: "8px 12px 12px", height: "560px" }}>
        <Tabs value={tab()} onChange={setTab} tabs={[...(p.live ? [{ id: "log" as const, label: "Live log" }] : []), { id: "results" as const, label: "Results" }]} />
        <div style={{ flex: 1, "min-height": 0 }}>
          <Show when={tab() === "log" && p.live}><LogPanel /></Show>
          <Show when={tab() === "results"}>
            <ResultsTable runId={p.runId} active={p.active()} canRetry={canRetry()} onRetry={p.onRetry} />
          </Show>
        </div>
      </div>
    </div>
  );
}
