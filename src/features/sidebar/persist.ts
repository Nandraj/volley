// Debounced persistence of collections edited in the Solid store.
import { unwrap } from "solid-js/store";
import { api } from "../../api";
import { collections, fail } from "../../store";
import type { Collection } from "../../types";

const timers = new Map<string, ReturnType<typeof setTimeout>>();
const inflight = new Set<Promise<void>>();

export const plain = <T,>(x: T): T => JSON.parse(JSON.stringify(unwrap(x))) as T;

export async function persistNow(id: string): Promise<void> {
  const t = timers.get(id);
  if (t) { clearTimeout(t); timers.delete(id); }
  const c = collections.find((x) => x.id === id);
  if (!c) return;
  // Snapshot synchronously: a complete, consistent collection, never a half-applied edit.
  const snapshot: Collection = plain(c);
  const p = api.saveCollection(snapshot).catch((e) => fail(e, "Could not save collection: ")).finally(() => { inflight.delete(p); });
  inflight.add(p);
  await p;
}
export function schedulePersist(id: string): void {
  const t = timers.get(id);
  if (t) clearTimeout(t);
  timers.set(id, setTimeout(() => { timers.delete(id); void persistNow(id); }, 300));
}
export function cancelPersist(id: string): void {
  const t = timers.get(id);
  if (t) { clearTimeout(t); timers.delete(id); }
}
/** Write every pending change now (call before anything that reads collections from disk). */
export async function flushSaves(): Promise<void> {
  const ids = [...timers.keys()];
  await Promise.all(ids.map((id) => persistNow(id)));
  await Promise.all([...inflight]);
}
