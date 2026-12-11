// Turns the string-based setup form into a validated LoadConfig.
import type { FileSettings, LoadConfig } from "../types";
import { parseExtensions, parseOptFloat, parseOptInt, parsePosInt, validateRun } from "./loadHelpers";

export interface SetupForm {
  total: string; concurrency: string; timeoutMs: string; rampUpSecs: string; delayMs: string; maxRps: string;
  stopErrorPct: string; minCalls: string;
  useFiles: boolean; dir: string; recursive: boolean; extensions: string; perCall: string; fieldName: string; seed: string; repeat: boolean;
}
export const DEFAULT_FORM: SetupForm = {
  total: "100", concurrency: "10", timeoutMs: "", rampUpSecs: "", delayMs: "", maxRps: "", stopErrorPct: "", minCalls: "20",
  useFiles: false, dir: "", recursive: false, extensions: "", perCall: "1", fieldName: "file", seed: "", repeat: false,
};
export type FormErrors = Partial<Record<keyof SetupForm, string>>;

export function buildConfig(f: SetupForm): { config: LoadConfig | null; errors: FormErrors } {
  const errors: FormErrors = {};
  const total = parsePosInt(f.total), conc = parsePosInt(f.concurrency);
  const v = validateRun(total, conc);
  if (v.total) errors.total = v.total;
  if (v.concurrency) errors.concurrency = v.concurrency;
  const timeout = parseOptInt(f.timeoutMs);
  if (timeout === null) errors.timeoutMs = "Whole milliseconds, at least 1 (or leave blank).";
  const ramp = parseOptFloat(f.rampUpSecs);
  if (ramp === null) errors.rampUpSecs = "A number of seconds (or leave blank).";
  const delay = parseOptInt(f.delayMs, true);
  if (delay === null) errors.delayMs = "Whole milliseconds (or leave blank).";
  const maxRps = parseOptFloat(f.maxRps);
  if (maxRps === null || maxRps === 0) errors.maxRps = "A positive number (or leave blank).";
  const stop = parseOptFloat(f.stopErrorPct);
  if (stop === null || (stop !== undefined && stop > 100)) errors.stopErrorPct = "A percentage from 0 to 100 (or leave blank).";
  const minCalls = parseOptInt(f.minCalls, true);
  if (minCalls === null) errors.minCalls = "Whole number (or leave blank).";
  let files: FileSettings | null = null;
  if (f.useFiles) {
    if (!f.dir.trim()) errors.dir = "Choose a folder.";
    const per = parsePosInt(f.perCall);
    if (per == null) errors.perCall = "Whole number of at least 1.";
    const seed = parseOptInt(f.seed, true);
    if (seed === null) errors.seed = "Whole number, or leave blank for random.";
    if (!f.fieldName.trim()) errors.fieldName = "Field name is required.";
    files = {
      dir: f.dir.trim(), recursive: f.recursive, extensions: parseExtensions(f.extensions), perCall: per ?? 1,
      fieldName: f.fieldName.trim() || "file", seed: seed ?? null, repeat: f.repeat,
    };
  }
  if (Object.keys(errors).length || total == null || conc == null) return { config: null, errors };
  const config: LoadConfig = {
    total, concurrency: conc, timeoutMs: timeout ?? null, rampUpMs: Math.round((ramp ?? 0) * 1000), delayMs: delay ?? 0,
    maxRps: maxRps ?? null, stopErrorRate: stop ?? null, minCallsForErrorRate: minCalls ?? 20, files,
  };
  return { config, errors };
}
