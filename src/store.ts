// Global app state shared by all features.
import { createSignal } from "solid-js";
import { createStore } from "solid-js/store";
import { api, errMsg } from "./api";
import type { Collection, Environment, Request } from "./types";

export const [collections, setCollections] = createStore<Collection[]>([]);
export const [environments, setEnvironments] = createStore<Environment[]>([]);
export const [activeEnvId, setActiveEnvId] = createSignal<string | null>(null);

export type View = "rest" | "load" | "runs";
export const [view, setView] = createSignal<View>("rest");

/** Request chosen as the load-test target (set by "Load test this request" in the REST view). */
export const [loadTarget, setLoadTarget] = createSignal<{ collectionId: string | null; request: Request } | null>(null);
export function openLoadTest(collectionId: string | null, request: Request) {
  setLoadTarget({ collectionId, request: JSON.parse(JSON.stringify(request)) as Request });
  setView("load");
}

export interface Toast { id: number; kind: "info" | "error" | "success"; text: string }
export const [toasts, setToasts] = createSignal<Toast[]>([]);
let toastSeq = 1;
export function toast(text: string, kind: Toast["kind"] = "info", ms = 4500) {
  const id = toastSeq++;
  setToasts((t) => [...t, { id, kind, text }]);
  setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), kind === "error" ? Math.max(ms, 8000) : ms);
}
export function fail(e: unknown, prefix = "") {
  toast(prefix + errMsg(e), "error");
}

export async function refreshCollections() {
  setCollections(await api.listCollections());
}
export async function refreshEnvironments() {
  setEnvironments(await api.listEnvironments());
}
export async function refreshAll() {
  await Promise.all([refreshCollections(), refreshEnvironments()]);
  const saved = await api.getSetting("activeEnvId");
  if (saved && environments.some((e) => e.id === saved)) setActiveEnvId(saved);
}
export function chooseEnv(id: string | null) {
  setActiveEnvId(id);
  void api.setSetting("activeEnvId", id ?? "");
}

/** Flat list of every request with its collection id and folder path (for pickers). */
export function allRequests(): { collectionId: string; collectionName: string; path: string; request: Request }[] {
  const out: { collectionId: string; collectionName: string; path: string; request: Request }[] = [];
  for (const c of collections) {
    const walk = (nodes: Collection["children"], prefix: string) => {
      for (const n of nodes) {
        if (n.type === "folder") walk(n.children, `${prefix}${n.name} / `);
        else out.push({ collectionId: c.id, collectionName: c.name, path: `${prefix}${n.name}`, request: n });
      }
    };
    walk(c.children, "");
  }
  return out;
}

// ---- import hand-off (App renders the ImportDialog when this is set) ----
import { open as openDialog } from "@tauri-apps/plugin-dialog";
export const [importPaths, setImportPaths] = createSignal<string[] | null>(null);
export async function pickImportFiles() {
  const sel = await openDialog({ multiple: true, filters: [{ name: "Collection or environment (JSON)", extensions: ["json"] }] });
  if (!sel) return;
  setImportPaths(Array.isArray(sel) ? sel : [sel]);
}
export const [showEnvManager, setShowEnvManager] = createSignal(false);
