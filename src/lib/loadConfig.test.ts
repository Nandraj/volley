// @vitest-environment node
import { describe, expect, it } from "vitest";
import { buildConfig, DEFAULT_FORM } from "./loadConfig";

describe("buildConfig", () => {
  it("accepts defaults", () => {
    const { config, errors } = buildConfig(DEFAULT_FORM);
    expect(errors).toEqual({});
    expect(config).toMatchObject({ total: 100, concurrency: 10, rampUpMs: 0, delayMs: 0, files: null, timeoutMs: null });
  });
  it("rejects C > N", () => {
    const { config, errors } = buildConfig({ ...DEFAULT_FORM, total: "5", concurrency: "6" });
    expect(config).toBeNull();
    expect(errors.concurrency).toBeTruthy();
  });
  it("converts ramp seconds to ms and parses optionals", () => {
    const { config } = buildConfig({ ...DEFAULT_FORM, rampUpSecs: "2.5", timeoutMs: "3000", maxRps: "50", stopErrorPct: "25" });
    expect(config).toMatchObject({ rampUpMs: 2500, timeoutMs: 3000, maxRps: 50, stopErrorRate: 25 });
  });
  it("validates file settings", () => {
    expect(buildConfig({ ...DEFAULT_FORM, useFiles: true }).errors.dir).toBeTruthy();
    const { config } = buildConfig({ ...DEFAULT_FORM, useFiles: true, dir: "/x", extensions: "jpg, png", perCall: "2", seed: "7" });
    expect(config?.files).toEqual({ dir: "/x", recursive: false, extensions: ["jpg", "png"], perCall: 2, fieldName: "file", seed: 7, repeat: false });
  });
  it("rejects bad numbers", () => {
    const { errors } = buildConfig({ ...DEFAULT_FORM, timeoutMs: "abc", stopErrorPct: "150", maxRps: "0" });
    expect(errors.timeoutMs && errors.stopErrorPct && errors.maxRps).toBeTruthy();
  });
});
