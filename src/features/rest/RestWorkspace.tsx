import { createMemo, For, onCleanup, onMount, Show } from "solid-js";
import { EmptyState, confirmDialog } from "../../ui";
import { collections, pickImportFiles } from "../../store";
import { ReportDialog } from "./ReportDialog";
import { reportTarget, setReportTarget, openReport } from "./reportState";
import { RequestTab, saveOrAsk } from "./RequestTab";
import { activeKey, closeTab, getTab, listenProgress, newTab, sendTab, setActiveKey, tabDirty, tabs } from "./tabsStore";
import "./rest.css";

export function RestWorkspace() {
  onMount(async () => {
    const un = await listenProgress();
    onCleanup(un);
  });
  const onKey = (e: KeyboardEvent) => {
    if (!(e.metaKey || e.ctrlKey)) return;
    const k = activeKey();
    if (!k) return;
    if (e.key === "Enter") { e.preventDefault(); void sendTab(k); }
    else if (e.key.toLowerCase() === "s" && !e.shiftKey) { e.preventDefault(); saveOrAsk(k); }
  };
  window.addEventListener("keydown", onKey);
  onCleanup(() => window.removeEventListener("keydown", onKey));

  const close = async (key: string) => {
    const t = getTab(key);
    if (!t) return;
    if (tabDirty(t) && !(await confirmDialog(`"${t.draft.name || "Untitled"}" has unsaved changes. Close and discard them?`, { title: "Unsaved changes", ok: "Discard", danger: true }))) return;
    closeTab(key);
  };
  const runTarget = createMemo(() => {
    const t = activeKey() ? getTab(activeKey()!) : undefined;
    const id = t?.collectionId ?? (collections.length === 1 ? collections[0].id : null);
    return id ? collections.find((c) => c.id === id) ?? null : null;
  });
  return (
    <div class="rest">
      <Show when={tabs.length} fallback={
        <EmptyState title="Send your first request" hint="Open a request from the sidebar, or start a new one. Everything stays on this machine.">
          <div class="row">
            <button class="btn primary" onClick={() => newTab()}>New request</button>
            <button class="btn" onClick={() => void pickImportFiles()}>Import collection…</button>
          </div>
        </EmptyState>
      }>
        <div class="tabbar" role="tablist" aria-label="Open requests">
          <For each={tabs}>{(t) => (
            <div class={`req-tab ${activeKey() === t.key ? "active" : ""}`} role="presentation" onAuxClick={(e) => { if (e.button === 1) void close(t.key); }}>
              <button class="nm" role="tab" aria-selected={activeKey() === t.key} onClick={() => setActiveKey(t.key)} title={t.draft.name}>
                <span class={`method ${t.draft.method}`}>{t.draft.method}</span> {t.draft.name || "Untitled"}
              </button>
              <Show when={tabDirty(t)}><span class="dot" title="Unsaved changes" aria-label="Unsaved changes" /></Show>
              <Show when={t.sending}><span class="muted" aria-label="Sending">…</span></Show>
              <button class="btn ghost icon" aria-label={`Close ${t.draft.name}`} onClick={() => void close(t.key)}>✕</button>
            </div>
          )}</For>
          <button class="btn ghost" style={{ margin: "2px 4px" }} aria-label="New request" title="New request" onClick={() => newTab()}>＋</button>
          <div class="grow" />
          <button class="btn small" style={{ margin: "4px 8px", "align-self": "center" }} disabled={!runTarget()}
            title={runTarget() ? `Run every request in "${runTarget()!.name}"` : "Open a request from a collection first"}
            onClick={() => { const c = runTarget(); if (c) openReport(c.id, null, c.name); }}>Run all{runTarget() ? `: ${runTarget()!.name}` : ""}</button>
        </div>
        <Show when={activeKey()} keyed>{(k) => <RequestTab tabKey={k} />}</Show>
      </Show>
      <Show when={reportTarget()} keyed>{(rt) => <ReportDialog target={rt} onClose={() => setReportTarget(null)} />}</Show>
    </div>
  );
}
