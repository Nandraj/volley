// Pure tree helpers for collections (folders + requests). All functions are side-effect free
// (except where noted) so they can be unit tested without the Solid store.
import { uid } from "../../factories";
import type { Auth, Collection, Folder, Node } from "../../types";

export type Container = Collection | Folder;
export const clone = <T,>(x: T): T => JSON.parse(JSON.stringify(x)) as T;

export function findContainer(cols: Collection[], id: string): Container | null {
  for (const c of cols) {
    if (c.id === id) return c;
    const f = findFolderIn(c.children, id);
    if (f) return f;
  }
  return null;
}
function findFolderIn(nodes: Node[], id: string): Folder | null {
  for (const n of nodes) {
    if (n.type !== "folder") continue;
    if (n.id === id) return n;
    const r = findFolderIn(n.children, id);
    if (r) return r;
  }
  return null;
}
export interface Loc { collection: Collection; parent: Container; index: number; node: Node }
export function findNode(cols: Collection[], nodeId: string): Loc | null {
  for (const c of cols) {
    const r = search(c, c, nodeId);
    if (r) return r;
  }
  return null;
}
function search(collection: Collection, parent: Container, id: string): Loc | null {
  for (let i = 0; i < parent.children.length; i++) {
    const n = parent.children[i];
    if (n.id === id) return { collection, parent, index: i, node: n };
    if (n.type === "folder") {
      const r = search(collection, n, id);
      if (r) return r;
    }
  }
  return null;
}
export function containsId(folder: Folder, id: string): boolean {
  return folder.children.some((c) => c.id === id || (c.type === "folder" && containsId(c, id)));
}
/** Can `nodeId` be dropped into `targetContainerId`? (A folder cannot go into itself or a descendant.) */
export function canMove(cols: Collection[], nodeId: string, targetContainerId: string): boolean {
  const loc = findNode(cols, nodeId);
  if (!loc) return false;
  if (!findContainer(cols, targetContainerId)) return false;
  if (loc.node.type === "folder") {
    if (loc.node.id === targetContainerId || containsId(loc.node, targetContainerId)) return false;
  }
  return true;
}
/**
 * Move a node into a container at `index` (index counted in the target array BEFORE removal, i.e. the
 * drop position). Returns a new collections array plus the ids of changed collections, or null if illegal.
 */
export function moveNode(cols: Collection[], nodeId: string, targetId: string, index: number): { cols: Collection[]; affected: string[] } | null {
  if (!canMove(cols, nodeId, targetId)) return null;
  const next = clone(cols);
  const from = findNode(next, nodeId)!;
  const target = findContainer(next, targetId)!;
  const sameList = from.parent === target;
  from.parent.children.splice(from.index, 1);
  let at = Math.max(0, Math.min(index, sameList ? from.parent.children.length + 1 : target.children.length));
  if (sameList && from.index < index) at -= 1;
  at = Math.max(0, Math.min(at, target.children.length));
  target.children.splice(at, 0, from.node);
  const tcol = next.find((c) => c.id === targetId || findContainer([c], targetId) !== null)!;
  return { cols: next, affected: [...new Set([from.collection.id, tcol.id])] };
}
/** Move `id` so it sits at drop position `index` (before-removal index) in `ids`. */
export function reorderIds(ids: string[], id: string, index: number): string[] {
  const from = ids.indexOf(id);
  if (from < 0) return ids;
  const out = ids.slice();
  out.splice(from, 1);
  out.splice(from < index ? index - 1 : index, 0, id);
  return out;
}

function freshAuth(a: Auth): void {
  if (a.type === "bearer" && a.token.secretRef) a.token.secretRef = uid();
  if (a.type === "tokenEndpoint") for (const f of a.fields) if (f.secret) f.secretRef = uid();
}
/** Deep copy with new ids (and new secret slots) for every node, optionally renamed. */
export function cloneNode<T extends Node>(n: T, name?: string): T {
  const c = clone(n);
  const walk = (x: Node, top: boolean) => {
    x.id = uid();
    if (top && name) x.name = name;
    freshAuth(x.auth);
    if (x.type === "folder") {
      for (const v of x.variables) if (v.secret) v.secretRef = uid();
      x.children.forEach((k) => walk(k, false));
    }
  };
  walk(c, true);
  return c;
}
/** Does a node (or any descendant) match a lower-cased search text by name/url? */
export function nodeMatches(n: Node, q: string): boolean {
  if (!q) return true;
  if (n.type === "folder") return n.name.toLowerCase().includes(q) || n.children.some((c) => nodeMatches(c, q));
  return n.name.toLowerCase().includes(q) || n.url.toLowerCase().includes(q);
}
/** The ancestors (collection first) that hold `requestId`, or null. */
export function ancestorsOf(col: Collection, requestId: string): Container[] | null {
  const walk = (c: Container, trail: Container[]): Container[] | null => {
    for (const n of c.children) {
      if (n.id === requestId) return trail;
      if (n.type === "folder") {
        const r = walk(n, [...trail, n]);
        if (r) return r;
      }
    }
    return null;
  };
  return walk(col, [col]);
}
export function describeAuth(a: Auth): string {
  switch (a.type) {
    case "inherit": return "inherit";
    case "none": return "no auth";
    case "bearer": return "bearer token";
    case "tokenEndpoint": return "token endpoint login";
    case "unsupported": return `unsupported (${a.kind})`;
  }
}
/** Effective auth of a request that says "inherit": nearest ancestor with a concrete auth. */
export function inheritedAuth(col: Collection | null, requestId: string): { auth: Auth | null; source: string } {
  if (!col) return { auth: null, source: "no collection" };
  const trail = ancestorsOf(col, requestId);
  if (!trail) return { auth: null, source: "no collection" };
  for (let i = trail.length - 1; i >= 0; i--) {
    const c = trail[i];
    if (c.auth.type !== "inherit") return { auth: c.auth, source: i === 0 ? `collection "${c.name}"` : `folder "${c.name}"` };
  }
  return { auth: null, source: `collection "${col.name}"` };
}

export type DropPos = "before" | "after" | "inside";
/**
 * Where would `dragId` land if dropped on `targetId` (a collection or node id) at `pos`?
 * Returns the target container and insert index, or null when illegal.
 */
export function resolveDrop(cols: Collection[], dragId: string, targetId: string, pos: DropPos): { containerId: string; index: number } | null {
  if (dragId === targetId) return null;
  let containerId: string;
  let index: number;
  const col = cols.find((c) => c.id === targetId);
  if (col) {
    containerId = col.id;
    index = col.children.length;
  } else {
    const loc = findNode(cols, targetId);
    if (!loc) return null;
    if (pos === "inside" && loc.node.type === "folder") {
      containerId = loc.node.id;
      index = loc.node.children.length;
    } else {
      containerId = loc.parent.id;
      index = loc.index + (pos === "after" ? 1 : 0);
    }
  }
  return canMove(cols, dragId, containerId) ? { containerId, index } : null;
}
