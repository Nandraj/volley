// @vitest-environment node
import { describe, expect, it } from "vitest";
import { asNode, newCollection, newFolder, newRequest } from "../../factories";
import { canMove, cloneNode, findNode, inheritedAuth, moveNode, nodeMatches, reorderIds } from "./treeOps";

function fixture() {
  const c1 = newCollection("A");
  const c2 = newCollection("B");
  const f1 = newFolder("f1");
  const f2 = newFolder("f2");
  const r1 = asNode(newRequest("r1"));
  const r2 = asNode(newRequest("r2"));
  const r3 = asNode(newRequest("r3"));
  f1.children.push(f2, r3);
  c1.children.push(f1, r1, r2);
  return { cols: [c1, c2], c1, c2, f1, f2, r1, r2, r3 };
}

describe("tree moves", () => {
  it("forbids dropping a folder into itself or descendants", () => {
    const { cols, f1, f2, c2 } = fixture();
    expect(canMove(cols, f1.id, f1.id)).toBe(false);
    expect(canMove(cols, f1.id, f2.id)).toBe(false);
    expect(canMove(cols, f2.id, f1.id)).toBe(true);
    expect(canMove(cols, f1.id, c2.id)).toBe(true);
    expect(moveNode(cols, f1.id, f2.id, 0)).toBeNull();
  });
  it("reorders within the same list", () => {
    const { cols, c1, r1, r2, f1 } = fixture();
    const res = moveNode(cols, f1.id, c1.id, 3)!; // drop after r2
    expect(res.cols[0].children.map((n) => n.id)).toEqual([r1.id, r2.id, f1.id]);
    const res2 = moveNode(cols, r2.id, c1.id, 0)!;
    expect(res2.cols[0].children.map((n) => n.id)).toEqual([r2.id, f1.id, r1.id]);
    expect(res2.affected).toEqual([c1.id]);
  });
  it("moves between collections and into folders; input is untouched", () => {
    const { cols, c1, c2, f1, r1, r3 } = fixture();
    const res = moveNode(cols, r1.id, c2.id, 0)!;
    expect(res.cols[1].children.map((n) => n.id)).toEqual([r1.id]);
    expect(res.cols[0].children.length).toBe(2);
    expect(new Set(res.affected)).toEqual(new Set([c1.id, c2.id]));
    expect(cols[0].children.length).toBe(3);
    const res2 = moveNode(cols, r1.id, f1.id, 1)!;
    expect(findNode(res2.cols, r1.id)!.parent.id).toBe(f1.id);
    expect(findNode(res2.cols, r3.id)).not.toBeNull();
  });
  it("reorders ids", () => {
    expect(reorderIds(["a", "b", "c"], "a", 3)).toEqual(["b", "c", "a"]);
    expect(reorderIds(["a", "b", "c"], "c", 0)).toEqual(["c", "a", "b"]);
    expect(reorderIds(["a", "b", "c"], "b", 1)).toEqual(["a", "b", "c"]);
  });
});

describe("misc", () => {
  it("clones with fresh ids", () => {
    const { f1 } = fixture();
    const c = cloneNode(f1, "copy");
    expect(c.name).toBe("copy");
    expect(c.id).not.toBe(f1.id);
    expect(c.children[1].id).not.toBe(f1.children[1].id);
  });
  it("filters by name or url", () => {
    const { f1, r1 } = fixture();
    r1.url = "http://x/Orders";
    expect(nodeMatches(r1, "orders")).toBe(true);
    expect(nodeMatches(f1, "r3")).toBe(true);
    expect(nodeMatches(f1, "zzz")).toBe(false);
  });
  it("resolves inherited auth from the nearest ancestor", () => {
    const { c1, f1, r3 } = fixture();
    c1.auth = { type: "none" };
    expect(inheritedAuth(c1, r3.id).source).toContain("collection");
    f1.auth = { type: "bearer", token: { value: "t" }, header: "Authorization", prefix: "Bearer " };
    const r = inheritedAuth(c1, r3.id);
    expect(r.auth?.type).toBe("bearer");
    expect(r.source).toContain("folder");
  });
});

import { resolveDrop } from "./treeOps";
describe("resolveDrop", () => {
  it("resolves before/after/inside and rejects cycles", () => {
    const { cols, c1, f1, f2, r1, r2 } = fixture();
    expect(resolveDrop(cols, r2.id, r1.id, "before")).toEqual({ containerId: c1.id, index: 1 });
    expect(resolveDrop(cols, r2.id, r1.id, "after")).toEqual({ containerId: c1.id, index: 2 });
    expect(resolveDrop(cols, r2.id, f1.id, "inside")).toEqual({ containerId: f1.id, index: 2 });
    expect(resolveDrop(cols, r2.id, c1.id, "inside")).toEqual({ containerId: c1.id, index: 3 });
    expect(resolveDrop(cols, f1.id, f2.id, "inside")).toBeNull();
    expect(resolveDrop(cols, f1.id, f2.id, "before")).toBeNull();
    expect(resolveDrop(cols, f1.id, f1.id, "after")).toBeNull();
  });
});
