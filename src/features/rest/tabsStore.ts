// Open request tabs: each holds a draft Request (deep copy), the last send result and view state.
import { batch, createEffect, createSignal } from "solid-js";
import { createStore, produce } from "solid-js/store";
import { api, errMsg, events } from "../../api";
import { asNode, newRequest, uid } from "../../factories";
import { activeEnvId, collections, keepFor, setCollections, toast } from "../../store";
import type { Request, SendResult, StoredMeta } from "../../types";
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
  /** A saved response being looked at instead of the latest one. */
  viewing: StoredMeta | null;
  viewResult: SendResult | null;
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
  setTabs(tabs.length, { key, collectionId, draft, savedJson: dirty ? "" : snap(draft), sub: "params", sending: false, sendId: null, progress: null, result: null, resultSendId: null, viewing: null, viewResult: null });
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
  // an unsaved request is gone for good once closed, so its stored responses go with it
  if (!t.collectionId) void api.responseClear(t.draft.id).catch(() => undefined);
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
    const res = await api.sendRequest({ request: stripType(t.draft), collectionId: t.collectionId, envId: activeEnvId(), sendId, keep: keepFor(t.draft.id) });
    setTabs((x) => x.key === key, { result: res, resultSendId: sendId, viewing: null, viewResult: null });
  } catch (e) {
    setTabs((x) => x.key === key, { result: { response: null, error: errMsg(e), errorKind: "invalid", request: null, missingVars: [], auth: "" }, resultSendId: null, viewing: null, viewResult: null });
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

/** Look at a saved response in the response pane (does not touch the latest result). */
export async function viewStored(key: string, meta: StoredMeta): Promise<void> {
  try {
    const doc = await api.responseGet(meta.id);
    if (!doc) { toast("That response no longer exists.", "error"); return; }
    setTabs((x) => x.key === key, { viewing: meta, viewResult: doc });
  } catch (e) { toast(errMsg(e), "error"); }
}
export function stopViewing(key: string): void {
  setTabs((x) => x.key === key, { viewing: null, viewResult: null });
}
/** Keep the latest response by hand (for requests that do not store responses automatically). */
export async function storeLatest(key: string): Promise<void> {
  const t = getTab(key);
  if (!t?.result?.response || t.result.storedId) return;
  try {
    const id = await api.responseStore(t.draft.id, plain(t.result));
    setTabs((x) => x.key === key && x.result !== null, "result", "storedId", id);
    toast("Response saved", "success", 1500);
  } catch (e) { toast(errMsg(e), "error"); }
}

// ---- open tabs survive a restart (including unsaved requests) ----
const [restored, setRestored] = createSignal(false);

interface SavedTab { key: string; collectionId: string | null; dirty: boolean; sub: SubTab; draft: Request }

function snapshotTabs() {
  return { active: activeKey(), tabs: tabs.map((t): SavedTab => ({ key: t.key, collectionId: t.collectionId, dirty: tabDirty(t), sub: t.sub, draft: stripType(t.draft) })) };
}

/** Write the open tabs to disk shortly after any change. Call once, from the root component. */
export function persistTabsAutomatically(): void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  createEffect(() => {
    if (!restored()) return;
    const state = snapshotTabs(); // reads (and so tracks) every tab
    clearTimeout(timer);
    timer = setTimeout(() => { void api.tabsSave(state).catch(() => undefined); }, 400);
  });
}

/** Reopen the tabs that were open last time. Needs the collections to be loaded already. */
export async function restoreTabs(): Promise<void> {
  try {
    const st = await api.tabsLoad();
    if (!st || !Array.isArray(st.tabs)) return;
    const loaded: TabState[] = [];
    for (const raw of st.tabs as SavedTab[]) {
      if (!raw?.draft?.id || !raw.key) continue;
      let cid = raw.collectionId;
      let draft = stripType(raw.draft);
      let dirty = raw.dirty;
      if (cid) {
        const loc = findNode(collections.filter((c) => c.id === cid), draft.id);
        if (!loc) { cid = null; dirty = true; }
        else if (!dirty && loc.node.type === "request") draft = stripType(loc.node as unknown as Request); // unchanged tab: show what is saved now
      } else dirty = true;
      const tab: TabState = { key: raw.key, collectionId: cid, draft, savedJson: dirty ? "" : snap(draft), sub: raw.sub ?? "params", sending: false, sendId: null, progress: null, result: null, resultSendId: null, viewing: null, viewResult: null };
      try {
        const last = (await api.responseList(draft.id, 1))[0];
        if (last) { tab.result = await api.responseGet(last.id); }
      } catch { /* a missing stored response is not an error */ }
      loaded.push(tab);
    }
    batch(() => {
      for (const t of loaded) setTabs(tabs.length, t);
      const want = st.active && loaded.some((t) => t.key === st.active) ? st.active : loaded.at(-1)?.key ?? null;
      setActiveKey(want);
    });
  } catch (e) {
    toast(`Could not reopen your tabs: ${errMsg(e)}`, "error");
  } finally {
    setRestored(true);
  }
}
