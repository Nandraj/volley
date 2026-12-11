// Sidebar operations on collections. All edits go through the Solid store and are persisted (debounced).
import { createSignal } from "solid-js";
import { produce, reconcile } from "solid-js/store";
import { api } from "../../api";
import { asNode, newCollection, newFolder, newRequest } from "../../factories";
import { collections, fail, refreshCollections, setCollections, toast } from "../../store";
import type { Collection, Node, Request } from "../../types";
import { confirmDialog, promptDialog } from "../../ui";
import { copyText } from "../../lib/clipboard";
import { openRequest, stripType, syncTabs } from "../rest/tabsStore";
import { openReport } from "../rest/reportState";
import { cancelPersist, flushSaves, persistNow, plain, schedulePersist } from "./persist";
import { cloneNode, findContainer, findNode, moveNode, reorderIds, type Container } from "./treeOps";
import { openIds } from "./treeState";

export const [exportJob, setExportJob] = createSignal<{ collectionId: string; folderId: string | null; name: string } | null>(null);
export const [settingsTarget, setSettingsTarget] = createSignal<{ collectionId: string; folderId: string | null } | null>(null);

function mutateCollection(id: string, fn: (c: Collection) => void): void {
  setCollections((c) => c.id === id, produce(fn));
  schedulePersist(id);
  syncTabs();
}
function mutateContainer(collectionId: string, containerId: string, fn: (c: Container) => void): void {
  mutateCollection(collectionId, (col) => { const t = findContainer([col], containerId); if (t) fn(t); });
}
const clean = (s: string | null): string | null => { const t = s?.trim(); return t ? t : null; };

export async function newCollectionFlow(): Promise<void> {
  const name = clean(await promptDialog("New collection", "New collection", "Create"));
  if (!name) return;
  const c = newCollection(name);
  setCollections(collections.length, c);
  await persistNow(c.id);
  openIds(c.id);
}
export async function renameCollection(id: string): Promise<void> {
  const c = collections.find((x) => x.id === id);
  const name = clean(await promptDialog("Rename collection", c?.name ?? ""));
  if (name) mutateCollection(id, (x) => { x.name = name; });
}
export async function duplicateCollectionFlow(id: string): Promise<void> {
  try {
    await flushSaves();
    await api.duplicateCollection(id);
    await refreshCollections();
    toast("Collection duplicated", "success", 2000);
  } catch (e) { fail(e, "Could not duplicate: "); }
}
export async function deleteCollectionFlow(id: string): Promise<void> {
  const c = collections.find((x) => x.id === id);
  if (!c || !(await confirmDialog(`Delete collection "${c.name}" and everything in it? This cannot be undone.`, { title: "Delete collection", ok: "Delete", danger: true }))) return;
  try {
    cancelPersist(id);
    await api.deleteCollection(id);
    setCollections((all) => all.filter((x) => x.id !== id));
    syncTabs();
  } catch (e) { fail(e, "Could not delete: "); }
}

export async function newRequestIn(collectionId: string, containerId: string | null): Promise<void> {
  const name = clean(await promptDialog("New request", "New request", "Create"));
  if (!name) return;
  const r = newRequest(name);
  mutateContainer(collectionId, containerId ?? collectionId, (c) => { c.children.push(asNode(r)); });
  openIds(collectionId, ...(containerId ? [containerId] : []));
  openRequest(collectionId, r);
}
export async function newFolderIn(collectionId: string, containerId: string | null): Promise<void> {
  const name = clean(await promptDialog("New folder", "New folder", "Create"));
  if (!name) return;
  const f = newFolder(name);
  mutateContainer(collectionId, containerId ?? collectionId, (c) => { c.children.push(f); });
  openIds(collectionId, ...(containerId ? [containerId] : []), f.id);
}
export async function renameNode(collectionId: string, node: Node): Promise<void> {
  const name = clean(await promptDialog(node.type === "folder" ? "Rename folder" : "Rename request", node.name));
  if (name) mutateCollection(collectionId, (col) => { const loc = findNode([col], node.id); if (loc) loc.node.name = name; });
}
export function duplicateNode(collectionId: string, node: Node): void {
  mutateCollection(collectionId, (col) => {
    const loc = findNode([col], node.id);
    if (loc) loc.parent.children.splice(loc.index + 1, 0, cloneNode(plain(loc.node), `${loc.node.name} copy`));
  });
}
export async function deleteNode(collectionId: string, node: Node): Promise<void> {
  const what = node.type === "folder" ? `folder "${node.name}" and everything in it` : `request "${node.name}"`;
  if (!(await confirmDialog(`Delete ${what}?`, { title: "Delete", ok: "Delete", danger: true }))) return;
  mutateCollection(collectionId, (col) => { const loc = findNode([col], node.id); if (loc) loc.parent.children.splice(loc.index, 1); });
}
export async function copyAsCurl(r: Request): Promise<void> {
  try { toast((await copyText(await api.curlExport(stripType(r)))) ? "cURL command copied" : "Copy failed", "info", 1800); }
  catch (e) { fail(e, "Could not build cURL: "); }
}
export const runAll = (collectionId: string, folderId: string | null, title: string) => openReport(collectionId, folderId, title);
export const exportCollectionFlow = (collectionId: string, folderId: string | null, name: string) => setExportJob({ collectionId, folderId, name });

/** Apply a drag-and-drop move of a request/folder. `index` is the drop position in the target's children. */
export function applyMove(nodeId: string, targetContainerId: string, index: number): void {
  const res = moveNode(plain(collections), nodeId, targetContainerId, index);
  if (!res) return;
  setCollections(reconcile(res.cols, { key: "id", merge: false }));
  for (const id of res.affected) schedulePersist(id);
  openIds(targetContainerId);
  syncTabs();
}
export function applyCollectionOrder(id: string, index: number): void {
  const ids = reorderIds(collections.map((c) => c.id), id, index);
  if (ids.join() === collections.map((c) => c.id).join()) return;
  const byId = new Map(plain(collections).map((c) => [c.id, c]));
  setCollections(reconcile(ids.map((i) => byId.get(i)!), { key: "id", merge: false }));
  api.reorderCollections(ids).catch((e) => fail(e, "Could not reorder: "));
}
