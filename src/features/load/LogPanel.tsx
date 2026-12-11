import { createMemo, createSignal, For, Show } from "solid-js";
import { Modal } from "../../ui";
import { VirtualRows } from "../../lib/VirtualRows";
import { fmtMs, fmtTime, statusClass } from "../../lib/format";
import { EVENT_ICON, EVENT_LABEL, filterLog, type LogFilter } from "../../lib/loadHelpers";
import { fmtNum } from "../../lib/format";
import type { LogLine } from "../../types";
import { toast } from "../../store";
import { dropped, logLines, setLogLines, LOG_CAP } from "./session";
import "./load.css";

const FILTERS: { id: LogFilter; label: string }[] = [
  { id: "all", label: "All" }, { id: "2xx", label: "2xx" }, { id: "4xx", label: "4xx" }, { id: "5xx", label: "5xx" }, { id: "errors", label: "Errors" },
];

export function HeadersTable(p: { headers: [string, string][] }) {
  return <table class="kvtable selectable"><tbody><For each={p.headers}>{([k, v]) => <tr><td>{k}</td><td class="mono" style={{ "word-break": "break-all" }}>{v}</td></tr>}</For></tbody></table>;
}

export function LogDetail(p: { line: LogLine; onClose: () => void }) {
  const l = () => p.line;
  return (
    <Modal title={`Log line #${l().seq}${l().callNo != null ? ` · call ${l().callNo}` : ""}`} width={720} onClose={p.onClose}
      footer={<button class="btn" onClick={p.onClose}>Close</button>}>
      <div class="col selectable">
        <div class="row wrap">
          <span class="muted">{fmtTime(l().tsMs)}</span><span>{EVENT_ICON[l().event]} {EVENT_LABEL[l().event]}</span>
          <Show when={l().status != null}><span class={`pill ${statusClass(l().status)}`}>{l().status}</span></Show>
          <Show when={l().durationMs != null}><span class="mono">{fmtMs(l().durationMs)}</span></Show>
          <Show when={l().file}><span class="mono">{l().file}</span></Show>
        </div>
        <Show when={l().message}><div>{l().message}</div></Show>
        <Show when={l().detail} fallback={<div class="muted">No request/response detail was recorded for this line.</div>}>
          {(d) => (
            <>
              <Show when={d().request}>{(r) => (
                <div class="col" style={{ gap: "4px" }}>
                  <h4>Request</h4>
                  <div class="mono"><span class={`method ${r().method}`}>{r().method}</span> {r().url}</div>
                  <HeadersTable headers={r().headers} />
                  <div class="muted">Body</div>
                  <pre class="snip mono">{r().body || "(empty)"}</pre>
                </div>
              )}</Show>
              <div class="col" style={{ gap: "4px" }}>
                <h4>Response</h4>
                <Show when={l().status != null}><div>Status <span class={`pill ${statusClass(l().status)}`}>{l().status}</span></div></Show>
                <Show when={d().responseHeaders.length}><HeadersTable headers={d().responseHeaders} /></Show>
                <div class="muted">Snippet</div>
                <pre class="snip mono">{d().snippet || "(empty)"}</pre>
              </div>
            </>
          )}
        </Show>
      </div>
    </Modal>
  );
}

export function LogPanel() {
  const [filter, setFilter] = createSignal<LogFilter>("all");
  const [search, setSearch] = createSignal("");
  const [freeze, setFreeze] = createSignal(false);
  const [sel, setSel] = createSignal<LogLine | null>(null);
  const filtered = createMemo(() => filterLog(logLines(), filter(), search()));
  return (
    <div class="col" style={{ gap: "6px", "min-height": 0, height: "100%" }}>
      <div class="row wrap">
        <strong>Live log</strong>
        <For each={FILTERS}>{(f) => <button class={`chip ${filter() === f.id ? "active" : ""}`} onClick={() => setFilter(f.id)} aria-pressed={filter() === f.id}>{f.label}</button>}</For>
        <input placeholder="Search file, message, call no, status" aria-label="Search log" value={search()} onInput={(e) => setSearch(e.currentTarget.value)} style={{ width: "250px" }} />
        <label class="row" style={{ gap: "4px" }}><input type="checkbox" checked={freeze()} onChange={(e) => setFreeze(e.currentTarget.checked)} aria-label="Pause scrolling" />Pause scrolling</label>
        <button class="btn small" onClick={() => { setLogLines([]); toast("Log view cleared (the full log stays on disk).", "info", 2500); }}>Clear view</button>
        <div class="grow" />
        <span class="muted">{fmtNum(filtered().length)} of {fmtNum(logLines().length)} shown</span>
      </div>
      <Show when={dropped() > 0}>
        <div class="muted" style={{ "font-size": "11px" }}>
          Showing the newest {fmtNum(LOG_CAP)} lines; {fmtNum(dropped())} lines were skipped from the live view because they arrived too fast. The full log is saved on disk.
        </div>
      </Show>
      <div class="vtable grow" style={{ "min-height": "160px" }}>
        <div class="vhead log-cols"><span>Time</span><span>Call</span><span>File</span><span>Status</span><span>Duration</span><span>Message</span><span>Event</span></div>
        <div class="vbody">
          <VirtualRows count={filtered().length} rowHeight={24} follow={!freeze()} renderRow={(i) => {
            const l = filtered()[i];
            if (!l) return null;
            return (
              <div class="vrow-cells log-cols" onClick={() => setSel(l)} role="button" tabindex={0} onKeyDown={(e) => { if (e.key === "Enter") setSel(l); }}>
                <span class="mono muted">{fmtTime(l.tsMs)}</span>
                <span class="mono">{l.callNo ?? ""}</span>
                <span class="mono" title={l.file ?? ""}>{l.file ?? ""}</span>
                <span>{l.status != null ? <span class={`pill ${statusClass(l.status)}`}>{l.status}</span> : null}</span>
                <span class="mono">{l.durationMs != null ? fmtMs(l.durationMs) : ""}</span>
                <span title={l.message ?? ""} class={l.event === "error" ? "err" : ""}>{l.message ?? ""}</span>
                <span class="muted">{EVENT_ICON[l.event]} {EVENT_LABEL[l.event]}</span>
              </div>
            );
          }} />
        </div>
      </div>
      <Show when={sel()}>{(l) => <LogDetail line={l()} onClose={() => setSel(null)} />}</Show>
    </div>
  );
}
