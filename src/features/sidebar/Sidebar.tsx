import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";
import { api } from "../../api";
import { fmtDateTime, statusClass } from "../../lib/format";
import { collections, fail, pickImportFiles, toast } from "../../store";
import type { HistoryEntry } from "../../types";
import { confirmDialog, EmptyState } from "../../ui";
import { save } from "@tauri-apps/plugin-dialog";
import { historyVersion, openCopy } from "../rest/tabsStore";
import { exportJob, newCollectionFlow, setExportJob, setSettingsTarget, settingsTarget } from "./actions";
import { MenuHost } from "./ContextMenu";
import { ExportOptionsDialog, ExportResultDialog } from "./ExportDialogs";
import { flushSaves } from "./persist";
import { SettingsDialog } from "./SettingsDialog";
import { CollectionRow } from "./TreeNode";
import { query, setQuery } from "./treeState";
import type { Warning } from "../../types";
import "./sidebar.css";

const WIDTH_KEY = "volley.sidebarWidth";
const clampW = (w: number) => Math.max(220, Math.min(560, w));

function History() {
  const [open, setOpen] = createSignal(false);
  const [items, setItems] = createSignal<HistoryEntry[]>([]);
  const load = () => api.listHistory(100).then(setItems).catch((e) => fail(e, "Could not load history: "));
  createEffect(() => { historyVersion(); if (open()) void load(); });
  const q = () => query().trim().toLowerCase();
  const shown = () => items().filter((h) => !q() || (h.url ?? "").toLowerCase().includes(q()) || h.request.name.toLowerCase().includes(q()));
  const clear = async () => {
    if (!(await confirmDialog("Clear the request history? Saved collections are not affected.", { title: "Clear history", ok: "Clear", danger: true }))) return;
    try { await api.clearHistory(); setItems([]); } catch (e) { fail(e); }
  };
  return (
    <div class="sb-section" style={{ "max-height": open() ? "38%" : undefined, "border-top": "1px solid var(--border)" }}>
      <div class="row" style={{ "padding-right": "8px" }}>
        <button class="sb-title" aria-expanded={open()} onClick={() => setOpen(!open())}>{open() ? "▾" : "▸"} History</button>
        <Show when={open()}><button class="btn small ghost" onClick={clear} disabled={!items().length} aria-label="Clear history">Clear</button></Show>
      </div>
      <Show when={open()}>
        <div class="sb-scroll">
          <Show when={shown().length} fallback={<div class="muted" style={{ padding: "4px 10px" }}>No history yet.</div>}>
            <For each={shown()}>{(h) => (
              <button class="hist-row" title={`${fmtDateTime(h.ts)}\n${h.url ?? ""}`} onClick={() => openCopy(h.request)}>
                <span class={`method mb ${h.method ?? ""}`} style={{ width: "42px", "text-align": "right" }}>{h.method}</span>
                <span class="ellipsis grow mono" style={{ "font-size": "12px" }}>{h.url}</span>
                <Show when={h.status !== null}><span class={`pill ${statusClass(h.status)}`} style={{ "font-size": "11px" }}>{h.status}</span></Show>
              </button>
            )}</For>
          </Show>
        </div>
      </Show>
    </div>
  );
}

function ExportHost() {
  const [result, setResult] = createSignal<{ path: string; warnings: Warning[] } | null>(null);
  const doExport = async (j: { collectionId: string; folderId: string | null; name: string }, includeSecrets: boolean) => {
    try {
      await flushSaves();
      const path = await save({ defaultPath: `${j.name.replace(/[\\/:*?"<>|]/g, "_")}.json`, filters: [{ name: "Collection v2.1 (JSON)", extensions: ["json"] }] });
      if (!path) return;
      const out = await api.exportCollection({ collectionId: j.collectionId, folderId: j.folderId, includeSecrets, path });
      setResult({ path: out.path || path, warnings: out.warnings });
      toast("Export finished", "success", 2500);
    } catch (e) { fail(e, "Export failed: "); }
  };
  return (
    <>
      <Show when={exportJob()}>{(j) => (
        <ExportOptionsDialog title={j().folderId ? "Export folder (v2.1)" : "Export collection (v2.1)"} what={j().name}
          onCancel={() => setExportJob(null)} onConfirm={(inc) => { const job = j(); setExportJob(null); void doExport(job, inc); }} />
      )}</Show>
      <Show when={result()}>{(r) => <ExportResultDialog path={r().path} warnings={r().warnings} onClose={() => setResult(null)} />}</Show>
    </>
  );
}

export function Sidebar() {
  const [width, setWidth] = createSignal(clampW(Number(localStorage.getItem(WIDTH_KEY)) || 290));
  const [dragging, setDragging] = createSignal(false);
  const startResize = (e: PointerEvent) => {
    e.preventDefault();
    const x0 = e.clientX, w0 = width();
    setDragging(true);
    const move = (m: PointerEvent) => setWidth(clampW(w0 + m.clientX - x0));
    const up = () => {
      setDragging(false);
      localStorage.setItem(WIDTH_KEY, String(width()));
      window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move); window.addEventListener("pointerup", up);
    onCleanup(up);
  };
  const q = () => query().trim().toLowerCase();
  return (
    <aside class="sidebar" style={{ width: `${width()}px` }} aria-label="Collections">
      <div class="sb-head">
        <button class="btn small" onClick={() => void newCollectionFlow()}>New collection</button>
        <button class="btn small" onClick={() => void pickImportFiles()}>Import collection…</button>
      </div>
      <div style={{ padding: "6px 10px" }}>
        <input type="search" style={{ width: "100%" }} placeholder="Search requests by name or URL" aria-label="Search requests" value={query()} onInput={(e) => setQuery(e.currentTarget.value)} />
      </div>
      <div class="sb-section grow">
        <div class="sb-title" style={{ cursor: "default" }}>Collections</div>
        <div class="sb-scroll">
          <Show when={collections.length} fallback={
            <EmptyState title="No collections yet" hint="Create a collection or import one to keep your requests organised." />
          }>
            <For each={collections}>{(c) => <CollectionRow collection={c} />}</For>
            <Show when={q() && !collections.some((c) => c.name.toLowerCase().includes(q()) || c.children.length)}><div class="muted" style={{ padding: "6px 10px" }}>No matches.</div></Show>
          </Show>
        </div>
      </div>
      <History />
      <div class={`sb-resize ${dragging() ? "drag" : ""}`} role="separator" aria-orientation="vertical" aria-label="Resize sidebar" onPointerDown={startResize} />
      <MenuHost />
      <ExportHost />
      <Show when={settingsTarget()}>{(t) => <SettingsDialog collectionId={t().collectionId} folderId={t().folderId} onClose={() => setSettingsTarget(null)} />}</Show>
    </aside>
  );
}
