// @vitest-environment node
import { describe, expect, it } from "vitest";
import { composeUrl, detectPathVars, normalizeUrlText, splitUrlInput, syncPathVars } from "./urlParams";
import type { KeyVal } from "../../types";

const k = (key: string, value: string, enabled = true): KeyVal => ({ key, value, enabled });

describe("url <-> params", () => {
  it("splits a query into rows", () => {
    const r = splitUrlInput("http://x/a?a=1&b=two%20words", []);
    expect(r.url).toBe("http://x/a");
    expect(r.query.map((q) => [q.key, q.value])).toEqual([["a", "1"], ["b", "two words"]]);
  });
  it("composes enabled rows only", () => {
    expect(composeUrl("http://x", [k("a", "1"), k("b", "2", false), k("", "z")])).toBe("http://x?a=1");
    expect(composeUrl("http://x", [])).toBe("http://x");
  });
  it("keeps disabled rows in place when editing the url", () => {
    const old = [k("a", "1"), k("off", "9", false), k("b", "2")];
    const r = splitUrlInput("http://x?a=5&b=2", old);
    expect(r.query.map((q) => q.key)).toEqual(["a", "off", "b"]);
    expect(r.query[0].value).toBe("5");
    const r2 = splitUrlInput("http://x?a=5", old);
    expect(r2.query.map((q) => q.key)).toEqual(["a", "off"]);
    const r3 = splitUrlInput("http://x", old);
    expect(r3.query.map((q) => q.key)).toEqual(["off"]);
  });
  it("round-trips special characters and bare keys", () => {
    const q = [k("a&b", "c=d#e%")];
    const text = composeUrl("http://x", q);
    expect(splitUrlInput(text, []).query[0]).toMatchObject({ key: "a&b", value: "c=d#e%" });
    expect(normalizeUrlText("http://x?a", [])).toBe("http://x?a=");
  });
});

describe("path variables", () => {
  it("detects :name only in the path", () => {
    expect(detectPathVars("http://localhost:8080/users/:id/posts/:postId?x=:no")).toEqual(["id", "postId"]);
    expect(detectPathVars("http://localhost:8080")).toEqual([]);
    expect(detectPathVars("localhost:8080/a/:x")).toEqual(["x"]);
  });
  it("keeps values and drops empty stale rows", () => {
    const r = syncPathVars("http://h/u/:id", [k("id", "7"), k("old", ""), k("keep", "v")]);
    expect(r.map((x) => [x.key, x.value])).toEqual([["id", "7"], ["keep", "v"]]);
  });
});
