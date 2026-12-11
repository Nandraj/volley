import { createEffect, createMemo, createSignal, For, on, onCleanup, Show } from "solid-js";
import { api } from "../../api";
import { Modal } from "../../ui";
import { VirtualRows } from "../../lib/VirtualRows";
import { baseName, fmtBytes, fmtMs, fmtNum, fmtTime, prettyJson, statusClass } from "../../lib/format";
import { truncate } from "../../lib/loadHelpers";
import { fail } from "../../store";
import type { RowQuery, RunRow } from "../../types";
import { ExportMenu } from "./ExportMenu";
import { HeadersTable } from "./LogPanel";
import "./load.css";

const PAGE = 200;
type Filter = NonNullable<RowQuery["filter"]>;
const FILTERS: Filter[] = ["all", "2xx", "3xx", "4xx", "5xx", "errors", "failed"];
const COLS: { label: string; sort?: string }[] = [
  { label: "Call", sort: "callNo" }, { label: "Start", sort: "startMs" }, { label: "File(s)" }, { label: "Size", sort: "fileSize" },
  { label: "Method", sort: "method" }, { label: "URL", sort: "url" }, { label: "Status", sort: "status" }, { label: "Time", sort: "durationMs" },
  { label: "Bytes", sort: "respBytes" }, { label: "Retries", sort: "retries" }, { label: "Error", sort: "error" }, { label: "Snippet" },
];

export function fileLabel(files: string[]): string {
  if (!files.length) return "";
  const first = baseName(files[0]);
  return files.length > 1 ? `${first} +${files.length - 1}` : first;
}

function RowDetail(p: { row: RunRow; onClose: () => void }) {
  const r = () => p.row;
  const headers = () => {
    const h = r().headers;
    if (!h) return null;
    return prettyJson(h) ?? h;
  };
  return (
    <Modal title={`Call ${r().callNo}`} width={720} onClose={p.onClose} footer={<button class="btn" onClick={p.onClose}>Close</button>}>
      <div class="col selectable">
        <table class="kvtable"><tbody>
          <tr><td>Started</td><td class="mono">+{fmtMs(r().startMs)}</td></tr>
          <tr><td>Request</td><td class="mono"><span class={`method ${r().method}`}>{r().method}</span> {r().url}</td></tr>
          <tr><td>Status</td><td>{r().status != null ? <span class={`pill ${statusClass(r().status)}`}>{r().status}</span> : "no response"} <span class="muted">({r().kind})</span></td></tr>
          <tr><td>Duration</td><td>{fmtMs(r().durationMs)}</td></tr>
          <tr><td>Response size</td><td>{fmtBytes(r().respBytes)}</td></tr>
          <tr><td>Retries</td><td>{r().retries}</td></tr>
          <Show when={r().error}><tr><td>Error</td><td class="err">{r().error}</td></tr></Show>
          <Show when={r().files.length}><tr><td>Files ({r().files.length}, {fmtBytes(r().fileSize)})</td><td class="mono" style={{ "word-break": "break-all" }}>
            <For each={r().files}>{(f) => <div>{f}</div>}</For></td></tr></Show>
        </tbody></table>
        <Show when={headers()}>{(h) => <><div class="muted">Response headers</div><pre class="snip mono">{h()}</pre></>}</Show>
        <div class="muted">Response snippet</div>
        <pre class="snip mono">{prettyJson(r().snippet) ?? (r().snippet || "(empty)")}</pre>
      </div>
    </Modal>
  );
}
export { HeadersTable };

function Cells(p: { get: () => RunRow | undefined; onOpen: (r: RunRow) => void }) {
  return (
    <Show when={p.get()} fallback={<div class="vrow-cells res-cols muted"><span>…</span></div>}>
      {(r) => (
        <div class="vrow-cells res-cols" role="button" tabindex={0} onClick={() => p.onOpen(r())} onKeyDown={(e) => { if (e.key === "Enter") p.onOpen(r()); }}>
          <span class="mono">{r().callNo}</span>
          <span class="mono muted">+{fmtMs(r().startMs)}</span>
          <span class="mono" title={r().files.map(baseName).join(", ")}>{fileLabel(r().files)}</span>
          <span class="mono">{r().files.length ? fmtBytes(r().fileSize) : ""}</span>
          <span class={`method ${r().method}`}>{r().method}</span>
          <span class="mono" title={r().url}>{r().url}</span>
          <span>{r().status != null ? <span class={`pill ${statusClass(r().status)}`}>{r().status}</span> : <span class="pill se">{r().kind}</span>}</span>
          <span class="mono">{fmtMs(r().durationMs)}</span>
          <span class="mono">{fmtBytes(r().respBytes)}</span>
          <span class="mono">{r().retries || ""}</span>
          <span class="err" title={r().error ?? ""}>{r().error ?? ""}</span>
          <span class="mono muted" title={r().snippet}>{truncate(r().snippet.replace(/\s+/g, " "), 80)}</span>
        </div>
      )}
    </Show>
  );
}

export function ResultsTable(p: { runId: string; active: boolean; canRetry: boolean; onRetry?: () => void }) {
  const [sortBy, setSortBy] = createSignal<string>("callNo");
  const [desc, setDesc] = createSignal(false);
  const [filter, setFilter] = createSignal<Filter>("all");
  const [searchText, setSearchText] = createSignal("");
  const [search, setSearch] = createSignal("");
  const [total, setTotal] = createSignal(0);
  const [ver, setVer] = createSignal(0);
  const [resetKey, setResetKey] = createSignal(0);
  const [sel, setSel] = createSignal<RunRow | null>(null);

  let pages = new Map<number, RunRow[]>();
  let inflight = new Set<number>();
  let gen = 0;
  let range = { start: 0, end: 0 };

  const query = createMemo(() => ({ sortBy: sortBy(), desc: desc(), filter: filter(), search: search() || null }));
  const isFiltered = () => filter() !== "all" || search() !== "";

  const fetchPage = async (pg: number, force: boolean) => {
    if (!force && (pages.has(pg) || inflight.has(pg))) return;
    if (inflight.has(pg)) return;
    inflight.add(pg);
    const g = gen;
    try {
      const out = await api.runRows(p.runId, { offset: pg * PAGE, limit: PAGE, ...query() });
      if (g !== gen) return;
      pages.set(pg, out.rows);
      setTotal(out.total);
      setVer((v) => v + 1);
    } catch (e) { if (g === gen) fail(e, "Could not load rows: "); } finally { if (g === gen) inflight.delete(pg); }
  };
  const ensureRange = (force: boolean) => {
    const last = Math.max(range.start, range.end - 1);
    for (let pg = Math.floor(range.start / PAGE); pg <= Math.floor(last / PAGE); pg++) void fetchPage(pg, force);
  };
  const onRange = (s: number, e: number) => { range = { start: s, end: e }; ensureRange(false); };
  const reset = () => {
    gen++; pages = new Map(); inflight = new Set(); setVer((v) => v + 1); setResetKey((k) => k + 1);
    range = { start: 0, end: Math.max(range.end - range.start, 30) };
    void fetchPage(0, true);
  };
  // reset on run / sort / filter / search change
  createEffect(on([() => p.runId, sortBy, desc, filter, search], () => { setTotal(0); reset(); }));
  // live refresh while active, plus a final refresh when it finishes
  createEffect(() => {
    if (!p.active) return;
    const t = setInterval(() => {
      // drop cached pages outside the viewport so they are refetched when scrolled to again
      const lo = Math.floor(range.start / PAGE), hi = Math.floor(Math.max(range.start, range.end - 1) / PAGE);
      for (const k of [...pages.keys()]) if (k < lo || k > hi) pages.delete(k);
      ensureRange(true);
    }, 1000);
    onCleanup(() => { clearInterval(t); gen++; inflight.clear(); ensureRange(true); });
  });
  let deb: ReturnType<typeof setTimeout> | undefined;
  const onSearch = (v: string) => { setSearchText(v); clearTimeout(deb); deb = setTimeout(() => setSearch(v.trim()), 250); };
  onCleanup(() => { clearTimeout(deb); gen++; });

  const clickSort = (s: string) => { if (sortBy() === s) setDesc(!desc()); else { setSortBy(s); setDesc(false); } };
  const rowAt = (i: number): RunRow | undefined => { ver(); return pages.get(Math.floor(i / PAGE))?.[i % PAGE]; };

  return (
    <div class="col" style={{ gap: "6px", height: "100%", "min-height": 0 }}>
      <div class="row wrap">
        <strong>Results</strong>
        <For each={FILTERS}>{(f) => <button class={`chip ${filter() === f ? "active" : ""}`} aria-pressed={filter() === f} onClick={() => setFilter(f)}>{f === "all" ? "All" : f}</button>}</For>
        <input placeholder="Search URL, file, error, status…" aria-label="Search results" value={searchText()} onInput={(e) => onSearch(e.currentTarget.value)} style={{ width: "240px" }} />
        <span class="muted">{fmtNum(total())} row{total() === 1 ? "" : "s"}</span>
        <div class="grow" />
        <Show when={p.onRetry}><button class="btn small" disabled={!p.canRetry} onClick={() => p.onRetry?.()} title={p.canRetry ? "Re-run only the calls that failed" : "No failed calls"}>Retry failed only</button></Show>
      </div>
      <ExportMenu runId={p.runId} query={query} filtered={isFiltered} />
      <div class="vtable grow" style={{ "min-height": "220px" }}>
        <div class="vtable-scroll"><div class="vtable-inner">
          <div class="vhead res-cols">
            <For each={COLS}>{(c) => c.sort
              ? <button onClick={() => clickSort(c.sort!)} aria-label={`Sort by ${c.label}`}>{c.label}{sortBy() === c.sort ? (desc() ? " ▼" : " ▲") : ""}</button>
              : <span>{c.label}</span>}</For>
          </div>
          <div class="vbody">
            <VirtualRows count={total()} rowHeight={26} resetKey={resetKey()} onRange={onRange}
              renderRow={(i) => <Cells get={() => rowAt(i)} onOpen={setSel} />} />
          </div>
        </div></div>
      </div>
      <Show when={sel()}>{(r) => <RowDetail row={r()} onClose={() => setSel(null)} />}</Show>
    </div>
  );
}
