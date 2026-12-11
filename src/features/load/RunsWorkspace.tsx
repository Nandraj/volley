import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import { api } from "../../api";
import { confirmDialog, EmptyState } from "../../ui";
import { fail, setView, toast } from "../../store";
import { fmtDateTime, fmtMs, fmtNum } from "../../lib/format";
import { emptySnapshot, type StateKey } from "../../lib/loadHelpers";
import type { RunMeta } from "../../types";
import { CompareView } from "./CompareView";
import { RunDetail, StateChip } from "./RunDetail";
import { openRunId, retryFailed, setOpenRunId } from "./session";
import "./load.css";

function cfgLine(m: RunMeta): string { return `${fmtNum(m.settings.config.total)} / ${m.settings.config.concurrency}`; }

function OpenRun(p: { id: string; onBack: () => void }) {
  const [meta, setMeta] = createSignal<RunMeta | null | undefined>(undefined);
  onMount(async () => { try { setMeta(await api.runGet(p.id)); } catch (e) { fail(e); setMeta(null); } });
  return (
    <Show when={meta() !== undefined} fallback={<div class="muted" style={{ padding: "16px" }}>Loading…</div>}>
      <Show when={meta()} fallback={<div class="callout error">Run not found.</div>}>
        {(m) => {
          const snapshot = () => m().summary?.summary ?? emptySnapshot(m().settings.config.total);
          const files = () => m().settings.config.files;
          return (
            <div class="col" style={{ gap: "12px" }}>
              <div class="row"><button class="btn" onClick={p.onBack}>← All runs</button><h3>{m().name ?? "Run"}</h3><span class="muted">{fmtDateTime(m().startedAt)}</span></div>
              <div class="panel" style={{ padding: "10px 12px" }}>
                <table class="kvtable selectable"><tbody>
                  <tr><td>Target</td><td class="mono"><span class={`method ${m().settings.target.method}`}>{m().settings.target.method}</span> {m().settings.target.url}</td></tr>
                  <tr><td>Auth</td><td>{m().settings.auth || "none"}</td></tr>
                  <tr><td>Calls / concurrency</td><td>{cfgLine(m())}</td></tr>
                  <Show when={files()}>{(f) => <tr><td>Files</td><td class="mono">{f().dir} ({f().perCall}/call{f().recursive ? ", recursive" : ""}{f().repeat ? ", repeat" : ""}; seed {f().seed ?? m().summary?.seed ?? "n/a"})</td></tr>}</Show>
                </tbody></table>
              </div>
              <Show when={m().state === "interrupted" && !m().summary}><div class="callout">This run was interrupted before it finished; the rows saved so far are shown below.</div></Show>
              <RunDetail runId={m().id} snapshot={snapshot} series={() => snapshot().series} state={() => m().state as StateKey}
                reason={() => m().summary?.reason} seed={() => m().summary?.seed ?? m().settings.config.files?.seed}
                active={() => m().state === "running"} live={false}
                onRetry={() => { void retryFailed(m()); }} />
            </div>
          );
        }}
      </Show>
    </Show>
  );
}

export function RunsWorkspace() {
  const [runs, setRuns] = createSignal<RunMeta[] | null>(null);
  const [open, setOpen] = createSignal<string | null>(openRunId());
  const [picked, setPicked] = createSignal<string[]>([]);
  const [comparing, setComparing] = createSignal(false);
  const load = async () => { try { setRuns(await api.runsList()); } catch (e) { fail(e); setRuns([]); } };
  onMount(() => { setOpenRunId(null); void load(); });
  const toggle = (id: string) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : p.length >= 2 ? [p[1], id] : [...p, id]));
  const del = async (m: RunMeta) => {
    if (!(await confirmDialog(`Delete run "${m.name ?? m.id.slice(0, 8)}" and all its results? This cannot be undone.`, { title: "Delete run", ok: "Delete", danger: true }))) return;
    try { await api.runDelete(m.id); setPicked((p) => p.filter((x) => x !== m.id)); toast("Run deleted.", "success"); await load(); } catch (e) { fail(e); }
  };
  const pair = createMemo(() => (picked().length === 2 ? (picked().map((id) => runs()?.find((r) => r.id === id)) as (RunMeta | undefined)[]) : null));
  const canCompare = () => { const p = pair(); return !!p && !!p[0]?.summary && !!p[1]?.summary; };
  return (
    <div class="load-root">
      <Show when={open()} fallback={
        <Show when={comparing() && pair() && pair()![0] && pair()![1]} fallback={
          <>
            <div class="row">
              <h3>Past runs</h3><div class="grow" />
              <span class="muted">Select two runs to compare</span>
              <button class="btn primary" disabled={!canCompare()} onClick={() => setComparing(true)} title={picked().length === 2 && !canCompare() ? "Both runs need a finished summary" : ""}>Compare</button>
              <button class="btn" onClick={() => void load()}>Refresh</button>
            </div>
            <Show when={runs() !== null} fallback={<div class="muted">Loading…</div>}>
              <Show when={runs()!.length} fallback={<EmptyState title="No runs yet" hint="Finished load tests appear here."><button class="btn primary" onClick={() => setView("load")}>Start a load test</button></EmptyState>}>
                <div class="panel" style={{ overflow: "auto" }}>
                  <div class="run-item head"><span /><span>Name</span><span>Date</span><span>State</span><span>Target</span><span>N / C</span><span>Completed</span><span>Errors</span><span>Req/s</span><span>p95</span><span /></div>
                  <For each={runs()!}>{(m) => (
                    <div class="run-item" role="button" tabindex={0} onClick={() => setOpen(m.id)} onKeyDown={(e) => { if (e.key === "Enter") setOpen(m.id); }}>
                      <input type="checkbox" aria-label={`Select run ${m.name ?? m.id}`} checked={picked().includes(m.id)} onClick={(e) => e.stopPropagation()} onChange={() => toggle(m.id)} />
                      <span title={m.name ?? ""}>{m.name ?? m.id.slice(0, 8)}</span>
                      <span class="muted">{fmtDateTime(m.startedAt)}</span>
                      <span><StateChip state={m.state} reason={m.summary?.reason} /></span>
                      <span class="mono muted" title={m.settings.target.url}>{m.settings.target.method} {m.settings.target.url}</span>
                      <span class="mono">{cfgLine(m)}</span>
                      <span class="mono">{m.summary ? fmtNum(m.summary.summary.completed) : "–"}</span>
                      <span class="mono">{m.summary ? fmtNum(m.summary.summary.failed) : "–"}</span>
                      <span class="mono">{m.summary ? m.summary.summary.rpsAvg.toFixed(1) : "–"}</span>
                      <span class="mono">{m.summary ? fmtMs(m.summary.summary.latency.p95) : "–"}</span>
                      <button class="btn ghost icon" aria-label="Delete run" onClick={(e) => { e.stopPropagation(); void del(m); }}>🗑</button>
                    </div>
                  )}</For>
                </div>
              </Show>
            </Show>
          </>
        }>
          <CompareView a={pair()![0]!} b={pair()![1]!} onBack={() => setComparing(false)} />
        </Show>
      }>
        {(id) => <OpenRun id={id()} onBack={() => { setOpen(null); void load(); }} />}
      </Show>
    </div>
  );
}
