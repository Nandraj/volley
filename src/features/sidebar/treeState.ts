import { createSignal } from "solid-js";

export const [expanded, setExpanded] = createSignal<ReadonlySet<string>>(new Set<string>());
export const [query, setQuery] = createSignal("");
export const isOpen = (id: string): boolean => query().trim() !== "" || expanded().has(id);
export function toggleOpen(id: string): void {
  setExpanded((s) => { const n = new Set(s); if (n.has(id)) n.delete(id); else n.add(id); return n; });
}
export function openIds(...ids: string[]): void {
  setExpanded((s) => new Set([...s, ...ids]));
}

export type DragItem = { kind: "node" | "collection"; id: string };
export const [drag, setDrag] = createSignal<DragItem | null>(null);
export type DropPos = "before" | "after" | "inside";
export const [dropMark, setDropMark] = createSignal<{ id: string; pos: DropPos } | null>(null);
