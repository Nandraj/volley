import { createMemo, createSignal, For, Show } from "solid-js";
import { save } from "@tauri-apps/plugin-dialog";
import { api } from "../../api";
import { CodeEditor, type EditorHandle, type Lang } from "../../lib/CodeEditor";
import { copyText } from "../../lib/clipboard";
import { fmtBytes, fmtDateTime, fmtMs, prettyJson, statusClass } from "../../lib/format";
import { Tabs } from "../../ui";
import { fail, keepFor, setKeep, toast } from "../../store";
import type { ResponseView } from "../../types";
import { ResponseHistory } from "./ResponseHistory";
import { getTab, stopViewing, storeLatest } from "./tabsStore";

type RTab = "body" | "headers" | "assertions" | "request";

const header = (r: ResponseView, name: string): string =>
  r.headers.find(([k]) => k.toLowerCase() === name)?.[1] ?? "";
function langOf(ct: string, body: string): Lang {
  const c = ct.toLowerCase();
  if (c.includes("json") || /^\s*[[{]/.test(body) && prettyJson(body) !== null) return "json";
  if (c.includes("html")) return "html";
  if (c.includes("xml")) return "xml";
  if (c.includes("javascript")) return "javascript";
  return "text";
}
const errTitle: Record<string, string> = {
  network: "Network error", timeout: "Timed out", file: "File problem", invalid: "Cannot send this request", cancelled: "Cancelled",
};

export function ResponsePane(p: { tabKey: string }) {
  const tab = () => getTab(p.tabKey);
  const [rtab, setRtab] = createSignal<RTab>("body");
  const [pretty, setPretty] = createSignal(true);
  const [wrap, setWrap] = createSignal(true);
  let handle: EditorHandle | undefined;
  const [history, setHistory] = createSignal(false);
  const viewing = () => tab()?.viewing ?? null;
  const result = () => (viewing() ? tab()?.viewResult : tab()?.result) ?? null;
  const keep = () => { const t = tab(); return t ? keepFor(t.draft.id) : false; };
  const resp = () => result()?.response ?? null;
  const lang = createMemo(() => { const r = resp(); return r ? langOf(header(r, "content-type"), r.body) : "text"; });
  const text = createMemo(() => {
    const r = resp();
    if (!r) return "";
    if (pretty() && lang() === "json") return prettyJson(r.body) ?? r.body;
    return r.body;
  });
  const saveToFile = async () => {
    const t = tab();
    const r = resp();
    if (!t?.resultSendId || !r) return;
    const ct = header(r, "content-type");
    const ext = ct.includes("json") ? "json" : ct.includes("html") ? "html" : ct.includes("xml") ? "xml" : ct.startsWith("text/") ? "txt" : "bin";
    try {
      const path = await save({ defaultPath: `response.${ext}` });
      if (!path) return;
      const n = await api.saveResponse(t.resultSendId, path);
      toast(`Saved ${fmtBytes(n)} to ${path}`, "success");
    } catch (e) { fail(e, "Could not save response: "); }
  };
  const copyBody = async () => { toast((await copyText(text())) ? "Body copied" : "Copy failed", "info", 1800); };
  const failedCount = () => resp()?.assertions.filter((a) => !a.passed).length ?? 0;
  const progressPct = () => { const g = tab()?.progress; return g && g.total > 0 ? Math.min(100, Math.round((g.sent / g.total) * 100)) : null; };

  return (
    <div class="col grow" style={{ "min-height": "0", gap: "6px" }}>
      <div class="row wrap" style={{ gap: "10px" }}>
        <b class="grow">Response</b>
        <label class="row" style={{ gap: "4px" }} title="Keep every response of this request so it is still here after you restart Volley">
          <input type="checkbox" checked={keep()} onChange={(e) => tab() && setKeep(tab()!.draft.id, e.currentTarget.checked)} />Save responses
        </label>
        <button class="btn small" onClick={() => setHistory(true)}>Saved responses…</button>
      </div>
      <Show when={viewing()}>{(v) => (
        <div class="callout info row wrap" style={{ gap: "8px" }}>
          <span class="grow">Showing a saved response from {fmtDateTime(v().ts)}.</span>
          <button class="btn small" onClick={() => stopViewing(p.tabKey)}>Back to latest</button>
        </div>
      )}</Show>
      <Show when={tab()?.sending}>
        <div class="col" style={{ gap: "4px" }}>
          <div class="muted">{progressPct() === null ? "Sending…" : `Uploading… ${progressPct()}% (${fmtBytes(tab()!.progress!.sent)} of ${fmtBytes(tab()!.progress!.total)})`}</div>
          <div class="progress" role="progressbar" aria-valuenow={progressPct() ?? undefined} aria-valuemin={0} aria-valuemax={100}><div style={{ width: `${progressPct() ?? 100}%` }} /></div>
        </div>
      </Show>
      <Show when={!result() && !tab()?.sending}>
        <div class="muted" style={{ padding: "16px" }}>Send the request (Ctrl/Cmd+Enter) to see the response here.</div>
      </Show>
      <Show when={result()}>{(r) => (
        <>
          <Show when={r().missingVars.length}>
            <div class="callout">Unresolved variables: <span class="mono">{r().missingVars.map((v) => `{{${v}}}`).join(", ")}</span>. Pick an environment or define them in the collection.</div>
          </Show>
          <Show when={r().error}>
            <div class="callout error" role="alert">
              <b>{errTitle[r().errorKind ?? ""] ?? "Error"}</b>
              <Show when={r().errorKind}><span class="muted"> ({r().errorKind})</span></Show>
              <div class="selectable" style={{ "white-space": "pre-wrap" }}>{r().error}</div>
            </div>
          </Show>
          <Show when={resp()}>{(rv) => (
            <>
              <div class="resp-bar">
                <span class={`pill ${statusClass(rv().status)}`} aria-label={`Status ${rv().status}`}>{rv().status} {rv().statusText}</span>
                <span class="muted">Time <b>{fmtMs(rv().durationMs)}</b></span>
                <span class="muted">Size <b>{fmtBytes(rv().size)}</b></span>
                <Show when={rv().assertions.length}>
                  <span class={`chip ${failedCount() ? "failed" : "passed"}`}>{failedCount() ? `${failedCount()} of ${rv().assertions.length} assertions failed` : `${rv().assertions.length} assertions passed`}</span>
                </Show>
                <Show when={r().auth}><span class="muted" title="Auth used for this send">Auth: {r().auth}</span></Show>
                <div class="grow" />
                <button class="btn small" onClick={copyBody}>Copy body</button>
                <Show when={!viewing() && !r().storedId}>
                  <button class="btn small" onClick={() => void storeLatest(p.tabKey)} title="Keep this response in the saved responses of this request">Keep this response</button>
                </Show>
                <Show when={r().storedId}><span class="chip passed" title="Stored with this request">saved</span></Show>
                <button class="btn small" onClick={saveToFile} disabled={!!viewing() || !tab()?.resultSendId} title={viewing() || !tab()?.resultSendId ? "Only the response of the latest send in this session can be written to a file" : undefined}>Save to file…</button>
              </div>
              <Tabs value={rtab()} onChange={setRtab} tabs={[
                { id: "body", label: "Body" }, { id: "headers", label: "Headers", badge: rv().headers.length },
                { id: "assertions", label: "Assertions", badge: rv().assertions.length || null }, { id: "request", label: "Sent request" },
              ]} />
              <Show when={rtab() === "body"}>
                <Show when={rv().bodyTruncated}><div class="callout info">The body was truncated for display. Use "Save to file…" to get the complete response.</div></Show>
                <Show when={rv().isBinary} fallback={
                  <>
                    <div class="row">
                      <div class="row" role="group" aria-label="Body format">
                        <button class={`btn small ${pretty() ? "primary" : ""}`} aria-pressed={pretty()} onClick={() => setPretty(true)}>Pretty</button>
                        <button class={`btn small ${!pretty() ? "primary" : ""}`} aria-pressed={!pretty()} onClick={() => setPretty(false)}>Raw</button>
                      </div>
                      <label class="row" style={{ gap: "4px" }}><input type="checkbox" checked={wrap()} onChange={(e) => setWrap(e.currentTarget.checked)} />Wrap</label>
                      <button class="btn small" onClick={() => handle?.openSearch()}>Search</button>
                      <span class="muted">{lang()}</span>
                    </div>
                    <div class="grow" style={{ "min-height": "80px" }} onKeyDown={(e) => { if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") { e.preventDefault(); handle?.openSearch(); } }}>
                      <CodeEditor value={text()} readOnly wrap={wrap()} language={lang()} onReady={(h) => { handle = h; }} />
                    </div>
                  </>
                }>
                  <div class="callout info">Binary response ({fmtBytes(rv().size)}). It is not shown. Use "Save to file…" to keep it.</div>
                </Show>
              </Show>
              <Show when={rtab() === "headers"}>
                <div class="grow" style={{ overflow: "auto" }}>
                  <table class="table selectable"><thead><tr><th>Name</th><th>Value</th></tr></thead>
                    <tbody><For each={rv().headers}>{([k, v]) => <tr><td class="mono">{k}</td><td class="mono" style={{ "word-break": "break-all" }}>{v}</td></tr>}</For></tbody></table>
                </div>
              </Show>
              <Show when={rtab() === "assertions"}>
                <div class="grow col" style={{ overflow: "auto" }}>
                  <Show when={rv().assertions.length} fallback={<div class="muted">No assertions on this request. Add some in the Assertions tab above.</div>}>
                    <For each={rv().assertions}>{(a) => (
                      <div class="row"><span class={`chip ${a.passed ? "passed" : "failed"}`}>{a.passed ? "pass" : "fail"}</span><span>{a.label}</span><span class="muted">{a.message}</span></div>
                    )}</For>
                  </Show>
                </div>
              </Show>
              <Show when={rtab() === "request"}>
                <div class="grow col" style={{ overflow: "auto" }}>
                  <Show when={r().request} fallback={<div class="muted">No request details.</div>}>{(q) => (
                    <>
                      <div class="mono selectable"><b>{q().method}</b> {q().url}</div>
                      <For each={q().headers}>{([k, v]) => <div class="mono selectable muted">{k}: {v}</div>}</For>
                      <Show when={q().body}><pre class="raw selectable">{q().body}</pre></Show>
                    </>
                  )}</Show>
                </div>
              </Show>
            </>
          )}</Show>
          <Show when={!resp() && r().request}>
            <div class="mono selectable muted ellipsis">{r().request!.method} {r().request!.url}</div>
          </Show>
        </>
      )}</Show>
      <Show when={history()}><ResponseHistory tabKey={p.tabKey} onClose={() => setHistory(false)} /></Show>
    </div>
  );
}
