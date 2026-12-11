import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { api, events } from "../../api";
import { uid } from "../../factories";
import { fmtMs } from "../../lib/format";
import { activeEnvId, fail } from "../../store";
import type { Report, ReportItem } from "../../types";
import { Modal } from "../../ui";
import { statusClass as statusPillClass } from "../../lib/format";
import { flushSaves } from "../sidebar/persist";
import type { ReportTarget } from "./reportState";

export function ReportDialog(p: { target: ReportTarget; onClose: () => void }) {
  const [items, setItems] = createSignal<ReportItem[]>([]);
  const [total, setTotal] = createSignal(0);
  const [report, setReport] = createSignal<Report | null>(null);
  const [running, setRunning] = createSignal(false);
  const [open, setOpen] = createSignal<Set<number>>(new Set());
  let reportId = "";
  let unlisten: (() => void) | undefined;
  let alive = true;

  const run = async () => {
    reportId = uid();
    setItems([]); setReport(null); setTotal(0); setOpen(new Set<number>()); setRunning(true);
    const id = reportId;
    try {
      await flushSaves();
      const r = await api.runAll({ collectionId: p.target.collectionId, folderId: p.target.folderId, envId: activeEnvId(), reportId: id });
      if (alive) { setReport(r); setItems(r.items); }
    } catch (e) { fail(e, "Run failed: "); }
    finally { if (alive) setRunning(false); }
  };
  onMount(async () => {
    unlisten = await events.onReportProgress((e) => {
      if (e.reportId !== reportId) return;
      setTotal(e.total);
      setItems((l) => [...l, e.item]);
    });
    if (alive) void run();
  });
  onCleanup(() => {
    alive = false;
    unlisten?.();
    if (running()) void api.cancelSend(reportId).catch(() => undefined);
  });
  const toggle = (i: number) => setOpen((s) => { const n = new Set(s); if (n.has(i)) n.delete(i); else n.add(i); return n; });
  const count = (o: ReportItem["outcome"]) => items().filter((x) => x.outcome === o).length;
  const pct = () => (total() ? Math.round((items().length / total()) * 100) : running() ? 0 : 100);

  return (
    <Modal title={`Run report: ${p.target.title}`} width={920} onClose={p.onClose} closeOnBackdrop={false}
      footer={<>
        <Show when={running()}><button class="btn danger" onClick={() => void api.cancelSend(reportId).catch(() => undefined)}>Cancel run</button></Show>
        <Show when={!running()}><button class="btn" onClick={() => void run()}>Run again</button></Show>
        <button class="btn primary" onClick={p.onClose}>Close</button>
      </>}>
      <div class="col" style={{ "min-width": "0" }}>
        <Show when={running()}>
          <div class="muted">Running… {items().length}{total() ? ` of ${total()}` : ""}</div>
          <div class="progress" role="progressbar" aria-valuenow={pct()} aria-valuemin={0} aria-valuemax={100}><div style={{ width: `${pct()}%` }} /></div>
        </Show>
        <div class="row wrap" aria-live="polite">
          <span class="chip passed">{count("passed")} passed</span>
          <span class="chip failed">{count("failed")} failed</span>
          <span class="chip error">{count("error")} errors</span>
          <span class="chip no-assertions">{count("no-assertions")} no assertions</span>
          <span class="chip cannot-run">{count("cannot-run")} cannot run</span>
          <Show when={report()}>{(r) => (
            <span class="muted">Total {fmtMs(r().durationMs)}<Show when={r().cancelled}> (cancelled)</Show></span>
          )}</Show>
        </div>
        <Show when={items().length === 0 && !running()}><div class="muted">This scope has no requests to run.</div></Show>
        <table class="table">
          <thead><tr><th style={{ width: "26px" }} /><th>Request</th><th>Outcome</th><th>Status</th><th>Time</th></tr></thead>
          <tbody>
            <For each={items()}>{(it, i) => (
              <>
                <tr style={{ cursor: "pointer" }} onClick={() => toggle(i())}>
                  <td><button class="btn ghost icon" aria-expanded={open().has(i())} aria-label={`Details for ${it.name}`} onClick={(e) => { e.stopPropagation(); toggle(i()); }}>{open().has(i()) ? "▾" : "▸"}</button></td>
                  <td><span class={`method ${it.method}`}>{it.method}</span> {it.path}</td>
                  <td><span class={`chip ${it.outcome}`}>{it.outcome}</span></td>
                  <td><Show when={it.status !== null} fallback="–"><span class={`pill ${statusPillClass(it.status)}`}>{it.status}</span></Show></td>
                  <td>{fmtMs(it.durationMs)}</td>
                </tr>
                <Show when={open().has(i())}>
                  <tr><td /><td colSpan={4}>
                    <div class="col selectable" style={{ gap: "3px" }}>
                      <div class="mono muted" style={{ "word-break": "break-all" }}>{it.method} {it.url}</div>
                      <Show when={it.error}><div class="callout error">{it.error}</div></Show>
                      <For each={it.assertions}>{(a) => (
                        <div class="row"><span class={`chip ${a.passed ? "passed" : "failed"}`}>{a.passed ? "pass" : "fail"}</span><span>{a.label}</span><span class="muted">{a.message}</span></div>
                      )}</For>
                      <Show when={!it.error && it.assertions.length === 0}><span class="muted">No assertions on this request.</span></Show>
                    </div>
                  </td></tr>
                </Show>
              </>
            )}</For>
          </tbody>
        </table>
      </div>
    </Modal>
  );
}
