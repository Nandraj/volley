import { For, Show } from "solid-js";
import { collections, openLoadTest } from "../../store";
import type { Collection, Folder, Node } from "../../types";
import { activeKey, getTab, openRequest, stripType } from "../rest/tabsStore";
import { showMenu, showMenuAt, type MenuItem } from "./ContextMenu";
import {
  applyCollectionOrder, applyMove, copyAsCurl, deleteCollectionFlow, deleteNode, duplicateCollectionFlow, duplicateNode,
  exportCollectionFlow, newFolderIn, newRequestIn, renameCollection, renameNode, runAll, setSettingsTarget,
} from "./actions";
import { nodeMatches, resolveDrop, type DropPos } from "./treeOps";
import { drag, dropMark, isOpen, query, setDrag, setDropMark, toggleOpen } from "./treeState";

const posOf = (e: DragEvent, canNest: boolean): DropPos => {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const y = (e.clientY - r.top) / r.height;
  if (canNest) return y < 0.25 ? "before" : y > 0.75 ? "after" : "inside";
  return y < 0.5 ? "before" : "after";
};

function dragProps(kind: "node" | "collection", id: string) {
  return {
    draggable: true as const,
    onDragStart: (e: DragEvent) => {
      e.dataTransfer?.setData("text/plain", id);
      if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
      setDrag({ kind, id });
    },
    onDragEnd: () => { setDrag(null); setDropMark(null); },
  };
}
const markClass = (id: string) => {
  const m = dropMark();
  return m && m.id === id ? `drop-${m.pos}` : "";
};

export function CollectionRow(p: { collection: Collection }) {
  const c = () => p.collection;
  const q = () => query().trim().toLowerCase();
  const visible = () => c().children.filter((n) => nodeMatches(n, q()));
  const menu = (): MenuItem[] => [
    { label: "New request", onClick: () => void newRequestIn(c().id, null) },
    { label: "New folder", onClick: () => void newFolderIn(c().id, null) },
    { sep: true },
    { label: "Rename", onClick: () => void renameCollection(c().id) },
    { label: "Duplicate", onClick: () => void duplicateCollectionFlow(c().id) },
    { label: "Export collection (v2.1)…", onClick: () => exportCollectionFlow(c().id, null, c().name) },
    { sep: true },
    { label: "Run all", onClick: () => runAll(c().id, null, c().name) },
    { label: "Collection settings", onClick: () => setSettingsTarget({ collectionId: c().id, folderId: null }) },
    { sep: true },
    { label: "Delete", danger: true, onClick: () => void deleteCollectionFlow(c().id) },
  ];
  const over = (e: DragEvent) => {
    const d = drag();
    if (!d) return;
    if (d.kind === "collection") {
      if (d.id === c().id) return;
      e.preventDefault();
      setDropMark({ id: c().id, pos: posOf(e, false) });
    } else if (resolveDrop(collections, d.id, c().id, "inside")) {
      e.preventDefault();
      setDropMark({ id: c().id, pos: "inside" });
    }
  };
  const drop = (e: DragEvent) => {
    const d = drag();
    const m = dropMark();
    setDrag(null); setDropMark(null);
    if (!d || !m) return;
    e.preventDefault();
    if (d.kind === "collection") applyCollectionOrder(d.id, collections.findIndex((x) => x.id === c().id) + (m.pos === "after" ? 1 : 0));
    else applyMove(d.id, c().id, c().children.length);
  };
  return (
    <div>
      <div class={`trow ${markClass(c().id)} ${drag()?.id === c().id ? "dragging" : ""}`} {...dragProps("collection", c().id)}
        onContextMenu={(e) => { e.preventDefault(); showMenu(e.clientX, e.clientY, menu()); }}
        onDragOver={over} onDragLeave={() => setDropMark(null)} onDrop={drop}>
        <span class="chev" aria-hidden="true">{isOpen(c().id) ? "▾" : "▸"}</span>
        <button class="label" style={{ "font-weight": "600" }} aria-expanded={isOpen(c().id)} onClick={() => toggleOpen(c().id)} title={c().name}>{c().name}</button>
        <button class="btn ghost icon more" aria-label={`Actions for collection ${c().name}`} aria-haspopup="menu" onClick={(e) => showMenuAt(e.currentTarget, menu())}>⋯</button>
      </div>
      <Show when={isOpen(c().id)}>
        <div class="tree-children">
          <For each={visible()}>{(n) => <NodeRow collectionId={c().id} node={n} />}</For>
          <Show when={c().children.length === 0}><div class="muted" style={{ padding: "2px 22px", "font-size": "12px" }}>Empty. Right-click to add requests.</div></Show>
        </div>
      </Show>
    </div>
  );
}

export function NodeRow(p: { collectionId: string; node: Node }) {
  const n = () => p.node;
  const folder = (): Folder | null => (p.node.type === "folder" ? p.node : null);
  const q = () => query().trim().toLowerCase();
  const method = () => (p.node.type === "request" ? p.node.method : "");
  const active = () => { const k = activeKey(); return !!k && getTab(k)?.draft.id === p.node.id; };
  const menu = (): MenuItem[] => {
    const f = p.node;
    if (f.type === "folder") return [
      { label: "New request", onClick: () => void newRequestIn(p.collectionId, f.id) },
      { label: "New folder", onClick: () => void newFolderIn(p.collectionId, f.id) },
      { sep: true },
      { label: "Rename", onClick: () => void renameNode(p.collectionId, f) },
      { label: "Duplicate", onClick: () => duplicateNode(p.collectionId, f) },
      { label: "Export folder (v2.1)…", onClick: () => exportCollectionFlow(p.collectionId, f.id, f.name) },
      { sep: true },
      { label: "Run folder", onClick: () => runAll(p.collectionId, f.id, f.name) },
      { label: "Folder settings", onClick: () => setSettingsTarget({ collectionId: p.collectionId, folderId: f.id }) },
      { sep: true },
      { label: "Delete", danger: true, onClick: () => void deleteNode(p.collectionId, f) },
    ];
    const r = f;
    return [
      { label: "Open", onClick: () => open() },
      { label: "Rename", onClick: () => void renameNode(p.collectionId, r) },
      { label: "Duplicate", onClick: () => duplicateNode(p.collectionId, r) },
      { sep: true },
      { label: "Copy as cURL", onClick: () => void copyAsCurl(stripType(r)) },
      { label: "Load test this request", onClick: () => openLoadTest(p.collectionId, stripType(r)) },
      { sep: true },
      { label: "Delete", danger: true, onClick: () => void deleteNode(p.collectionId, r) },
    ];
  };
  const open = () => { const nd = p.node; if (nd.type === "request") openRequest(p.collectionId, stripType(nd)); };
  const over = (e: DragEvent) => {
    const d = drag();
    if (!d || d.kind !== "node") return;
    const pos = posOf(e, folder() !== null);
    if (resolveDrop(collections, d.id, n().id, pos)) { e.preventDefault(); setDropMark({ id: n().id, pos }); }
    else setDropMark(null);
  };
  const drop = (e: DragEvent) => {
    const d = drag();
    const m = dropMark();
    setDrag(null); setDropMark(null);
    if (!d || !m || d.kind !== "node") return;
    e.preventDefault();
    const r = resolveDrop(collections, d.id, n().id, m.pos);
    if (r) applyMove(d.id, r.containerId, r.index);
  };
  return (
    <div>
      <div class={`trow ${active() ? "active" : ""} ${markClass(n().id)} ${drag()?.id === n().id ? "dragging" : ""}`} {...dragProps("node", n().id)}
        onContextMenu={(e) => { e.preventDefault(); showMenu(e.clientX, e.clientY, menu()); }}
        onDragOver={over} onDragLeave={() => setDropMark(null)} onDrop={drop}>
        <Show when={folder()} fallback={<>
          <span class="chev" />
          <span class={`method mb ${method()}`}>{method()}</span>
        </>}>
          <span class="chev" aria-hidden="true">{isOpen(n().id) ? "▾" : "▸"}</span>
          <span aria-hidden="true">📁</span>
        </Show>
        <button class="label" aria-expanded={folder() ? isOpen(n().id) : undefined} title={n().name}
          onClick={() => { if (folder()) toggleOpen(n().id); else open(); }}>{n().name}</button>
        <button class="btn ghost icon more" aria-label={`Actions for ${n().name}`} aria-haspopup="menu" onClick={(e) => showMenuAt(e.currentTarget, menu())}>⋯</button>
      </div>
      <Show when={folder() && isOpen(n().id)}>
        <div class="tree-children">
          <For each={folder()!.children.filter((x) => nodeMatches(x, q()))}>{(k) => <NodeRow collectionId={p.collectionId} node={k} />}</For>
          <Show when={folder()!.children.length === 0}><div class="muted" style={{ padding: "2px 22px", "font-size": "12px" }}>Empty folder</div></Show>
        </div>
      </Show>
    </div>
  );
}
