// Pure helpers: keep the URL text and the query-params table in sync, and detect :pathVars.
import type { KeyVal } from "../../types";

const encPart = (s: string): string => s.replace(/[%&#=]/g, (c) => "%" + c.charCodeAt(0).toString(16).toUpperCase().padStart(2, "0"));
const decPart = (s: string): string => {
  try { return decodeURIComponent(s); } catch { return s; }
};
/** A row that contributes to the URL text. */
const active = (q: KeyVal): boolean => q.enabled && q.key !== "";

/** Base URL (no query) + enabled params -> the text shown in the URL box. */
export function composeUrl(base: string, query: KeyVal[]): string {
  const qs = query.filter(active).map((q) => `${encPart(q.key)}=${encPart(q.value)}`);
  if (!qs.length) return base;
  return `${base}${base.includes("?") ? "&" : "?"}${qs.join("&")}`;
}

/**
 * Text typed in the URL box -> base URL + query rows.
 * Disabled / empty-key rows keep their position; active rows are replaced by what the text says.
 */
export function splitUrlInput(text: string, old: KeyVal[]): { url: string; query: KeyVal[] } {
  const i = text.indexOf("?");
  if (i < 0) {
    return { url: text, query: old.filter((q) => !active(q)) };
  }
  const base = text.slice(0, i);
  const parsed = text.slice(i + 1).split("&").filter((p) => p !== "").map((p) => {
    const eq = p.indexOf("=");
    return eq < 0 ? { key: decPart(p), value: "" } : { key: decPart(p.slice(0, eq)), value: decPart(p.slice(eq + 1)) };
  });
  const out: KeyVal[] = [];
  let n = 0;
  for (const o of old) {
    if (!active(o)) { out.push(o); continue; }
    if (n < parsed.length) { out.push({ ...o, key: parsed[n].key, value: parsed[n].value }); n++; }
  }
  for (; n < parsed.length; n++) out.push({ key: parsed[n].key, value: parsed[n].value, enabled: true });
  return { url: base, query: out };
}

/** Normalised form of a typed URL, used to tell "user typed" from "table changed". */
export const normalizeUrlText = (text: string, old: KeyVal[]): string => {
  const s = splitUrlInput(text, old);
  return composeUrl(s.url, s.query);
};

/** `:name` segments in the path part of the URL (same rule the backend uses). */
export function detectPathVars(url: string): string[] {
  const ps = url.includes("://") ? url.indexOf("://") + 3 : 0;
  const slash = url.indexOf("/", ps);
  if (slash < 0) return [];
  const path = url.slice(slash).split("?")[0];
  const out: string[] = [];
  for (const m of path.matchAll(/\/:([A-Za-z_][A-Za-z0-9_]*)/g)) if (!out.includes(m[1])) out.push(m[1]);
  return out;
}

/** Detected names first (keeping their values), then user rows that still hold a value. */
export function syncPathVars(url: string, existing: KeyVal[]): KeyVal[] {
  const names = detectPathVars(url);
  const out: KeyVal[] = names.map((n) => existing.find((e) => e.key === n) ?? { key: n, value: "", enabled: true });
  for (const e of existing) if (!names.includes(e.key) && e.value !== "") out.push(e);
  return out;
}
