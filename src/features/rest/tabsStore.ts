// Open request tabs: each holds a draft Request (deep copy), the last send result and view state.
import { batch, createSignal } from "solid-js";
import { createStore, produce } from "solid-js/store";
import { api, errMsg, events } from "../../api";
import { asNode, newRequest, uid } from "../../factories";
import { activeEnvId, collections, setCollections, toast } from "../../store";
import type { Request, SendResult } from "../../types";
import { flushSaves, plain, schedulePersist } from "../sidebar/persist";
import { findContainer, findNode } from "../sidebar/treeOps";

export type SubTab = "params" | "headers" | "body" | "auth" | "assertions" | "scripts" | "docs";
export interface TabState {
  key: string;
  collectionId: string | null;
  draft: Request;
  savedJson: string;
  sub: SubTab;
  sending: boolean;
  sendId: string | null;
  progress: { sent: number; total: number } | null;
  result: SendResult | null;
  resultSendId: string | null;
}

export const [tabs, setTabs] = createStore<TabState[]>([]);
export const [activeKey, setActiveKey] = createSignal<string | null>(null);
/** Bumped after each send so the History list reloads. */
export const [historyVersion, setHistoryVersion] = createSignal(0);

export const stripType = (r: Request): Request => {
  const c = plain(r) as Request & { type?: string };
  delete c.type;
  return c;
};
const snap = (r: Request) => JSON.stringify(r); // tracks when called on a store proxy

export const getTab = (key: string): TabState | undefined => tabs.find((t) => t.key === key);
export const tabDirty = (t: TabState): boolean => snap(t.draft) !== t.savedJson;

function push(collectionId: string | null, req: Request, dirty: boolean): string {
  const key = uid();
  const draft = stripType(req);
  setTabs(tabs.length, { key, collectionId, draft, savedJson: dirty ? "" : snap(draft), sub: "params", sending: false, sendId: null, progress: null, result: null, resultSendId: null });
  setActiveKey(key);
  return key;
}
export function openRequest(collectionId: string, req: Request): void {
  const ex = tabs.find((t) => t.collectionId === collectionId && t.draft.id === req.id);
  if (ex) { setActiveKey(ex.key); return; }
  push(collectionId, req, false);
}
export function newTab(): string {
  return push(null, newRequest(), true);
}
/** Open a copy as a new unsaved tab (history, imports). */
export function openCopy(req: Request): string {
  const c = stripType(req);
  c.id = uid();
  return push(null, c, true);
}
export function updateDraft(key: string, fn: (d: Request) => void): void {
  setTabs((t) => t.key === key, produce((t) => fn(t.draft)));
}
export function setSub(key: string, sub: SubTab): void {
  setTabs((t) => t.key === key, "sub", sub);
}
export function closeTab(key: string): void {
  const i = tabs.findIndex((t) => t.key === key);
  if (i < 0) return;
  const t = tabs[i];
  if (t.sendId && t.sending) void api.cancelSend(t.sendId).catch(() => undefined);
  const wasActive = activeKey() === key;
  batch(() => {
    setTabs((all) => all.filter((x) => x.key !== key));
    if (wasActive) setActiveKey(tabs.length ? tabs[Math.min(i, tabs.length - 1)].key : null);
  });
}

/** Write the draft back into its collection node and persist. Returns false if the tab has no collection. */
export function saveTab(key: string): boolean {
  const t = getTab(key);
  if (!t || !t.collectionId) return false;
  const cid = t.collectionId;
  const copy = stripType(t.draft);
  let found = false;
  setCollections((c) => c.id === cid, produce((col) => {
    const loc = findNode([col], copy.id);
    if (loc) { loc.parent.children[loc.index] = asNode(copy); found = true; }
  }));
  if (!found) {
    toast("This request no longer exists in its collection. Use Save to collection…", "error");
    setTabs((x) => x.key === key, "collectionId", null);
    return false;
  }
  schedulePersist(cid);
  setTabs((x) => x.key === key, "savedJson", snap(copy));
  return true;
}
export function saveTabToCollection(key: string, collectionId: string, folderId: string | null): boolean {
  const t = getTab(key);
  if (!t) return false;
  const copy = stripType(t.draft);
  let ok = false;
  setCollections((c) => c.id === collectionId, produce((col) => {
    const target = folderId ? findContainer([col], folderId) : col;
    if (target) { target.children.push(asNode(copy)); ok = true; }
  }));
  if (!ok) return false;
  schedulePersist(collectionId);
  setTabs((x) => x.key === key, { collectionId, savedJson: snap(copy) });
  return true;
}

/** After sidebar edits: re-link tabs to wherever their request lives now (or detach). Optionally refresh names. */
export function syncTabs(): void {
  for (const t of [...tabs]) {
    if (!t.collectionId) continue;
    let loc = findNode(collections.filter((c) => c.id === t.collectionId), t.draft.id);
    let cid: string | null = t.collectionId;
    if (!loc) {
      loc = findNode(collections, t.draft.id);
      cid = loc ? loc.collection.id : null;
    }
    if (cid !== t.collectionId) setTabs((x) => x.key === t.key, cid ? { collectionId: cid } : { collectionId: null, savedJson: "" });
    if (loc && loc.node.name !== t.draft.name) {
      // rename made elsewhere: keep draft and saved copy in step so it does not look dirty
      const wasDirty = tabDirty(t);
      setTabs((x) => x.key === t.key, "draft", "name", loc!.node.name);
      if (!wasDirty) setTabs((x) => x.key === t.key, "savedJson", snap(t.draft));
    }
  }
}

export async function sendTab(key: string): Promise<void> {
  const t = getTab(key);
  if (!t || t.sending) return;
  const sendId = uid();
  setTabs((x) => x.key === key, { sending: true, sendId, progress: null, result: null });
  try {
    await flushSaves(); // inherited auth/variables are read from the stored collection
    const res = await api.sendRequest({ request: stripType(t.draft), collectionId: t.collectionId, envId: activeEnvId(), sendId });
    setTabs((x) => x.key === key, { result: res, resultSendId: sendId });
  } catch (e) {
    setTabs((x) => x.key === key, { result: { response: null, error: errMsg(e), errorKind: "invalid", request: null, missingVars: [], auth: "" }, resultSendId: null });
  } finally {
    setTabs((x) => x.key === key, { sending: false, progress: null });
    setHistoryVersion((v) => v + 1);
  }
}
export function cancelTab(key: string): void {
  const t = getTab(key);
  if (t?.sendId && t.sending) void api.cancelSend(t.sendId).catch(() => undefined);
}

/** Subscribe to upload progress; returns an unsubscribe function. */
export async function listenProgress(): Promise<() => void> {
  const un = await events.onSendProgress((p) => {
    setTabs((t) => t.sendId === p.sendId && t.sending, "progress", { sent: p.sent, total: p.total });
  });
  return un;
}
