// @vitest-environment node
import { describe, expect, it } from "vitest";
import type { LogLine } from "../types";
import { appendCapped, compareMetrics, deltaClass, emptySnapshot, filterLog, fmtPct, parseExtensions, parseOptInt, parsePosInt, pctChange, sortedCodes, validateRun } from "./loadHelpers";

const line = (o: Partial<LogLine>): LogLine => ({ seq: 1, tsMs: 0, callNo: 1, event: "response", file: null, status: 200, durationMs: 5, message: null, ...o });

describe("validation", () => {
  it("parses positive ints strictly", () => {
    expect(parsePosInt("12")).toBe(12);
    for (const s of ["", "0", "1.5", "-3", "1e3", "abc"]) expect(parsePosInt(s)).toBeNull();
  });
  it("optional ints", () => {
    expect(parseOptInt("")).toBeUndefined();
    expect(parseOptInt("0")).toBeNull();
    expect(parseOptInt("0", true)).toBe(0);
    expect(parseOptInt("x")).toBeNull();
  });
  it("enforces 1<=C<=N", () => {
    expect(validateRun(100, 10)).toEqual({});
    expect(validateRun(10, 10)).toEqual({});
    expect(validateRun(10, 11).concurrency).toBeDefined();
    expect(validateRun(null, 5).total).toBeDefined();
    expect(validateRun(5, null).concurrency).toBeDefined();
  });
  it("parses extensions", () => {
    expect(parseExtensions("jpg, .PNG;*.gif jpg")).toEqual(["jpg", "png", "gif"]);
    expect(parseExtensions("")).toEqual([]);
  });
});

describe("log filtering", () => {
  const lines = [
    line({ seq: 1, status: 200, file: "a.jpg" }),
    line({ seq: 2, status: 404, callNo: 22 }),
    line({ seq: 3, status: 503, message: "Bad Gateway" }),
    line({ seq: 4, status: null, event: "error", message: "timeout" }),
  ];
  it("filters by class", () => {
    expect(filterLog(lines, "2xx", "").map((l) => l.seq)).toEqual([1]);
    expect(filterLog(lines, "4xx", "").map((l) => l.seq)).toEqual([2]);
    expect(filterLog(lines, "5xx", "").map((l) => l.seq)).toEqual([3]);
    expect(filterLog(lines, "errors", "").map((l) => l.seq)).toEqual([2, 3, 4]);
  });
  it("searches file, message, call no, status", () => {
    expect(filterLog(lines, "all", "A.JPG").map((l) => l.seq)).toEqual([1]);
    expect(filterLog(lines, "all", "gateway").map((l) => l.seq)).toEqual([3]);
    expect(filterLog(lines, "all", "22").map((l) => l.seq)).toEqual([2]);
    expect(filterLog(lines, "all", "503").map((l) => l.seq)).toEqual([3]);
  });
  it("caps appended lines to the newest", () => {
    expect(appendCapped([1, 2, 3], [4, 5], 4)).toEqual([2, 3, 4, 5].slice(-4));
    const a = [1];
    expect(appendCapped(a, [], 3)).toBe(a);
  });
});

describe("compare math", () => {
  it("percent change", () => {
    expect(pctChange(100, 150)).toBe(50);
    expect(pctChange(0, 0)).toBe(0);
    expect(pctChange(0, 5)).toBeNull();
    expect(fmtPct(12.34)).toBe("+12%");
    expect(fmtPct(-3.21)).toBe("-3.2%");
    expect(fmtPct(null)).toBe("n/a");
  });
  it("colors by direction", () => {
    expect(deltaClass(100, 80, "lower")).toBe("good");
    expect(deltaClass(100, 120, "lower")).toBe("bad");
    expect(deltaClass(10, 20, "higher")).toBe("good");
    expect(deltaClass(5, 5, "lower")).toBe("flat");
    expect(deltaClass(5, 9, "none")).toBe("flat");
  });
  it("builds metric rows", () => {
    const a = emptySnapshot(10), b = emptySnapshot(10);
    b.latency.p95 = 20;
    const row = compareMetrics(a, b).find((r) => r.label === "Latency p95");
    expect(row?.b).toBe(20);
    expect(sortedCodes({ "404": 1, "200": 5 })).toEqual([[200, 5], [404, 1]]);
  });
});
