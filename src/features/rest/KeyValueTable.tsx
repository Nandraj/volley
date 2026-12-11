import { For, Show } from "solid-js";
import type { KeyVal } from "../../types";
import type { Mut } from "./mut";

export function KeyValueTable(p: {
  rows: KeyVal[];
  mutate: Mut<KeyVal[]>;
  label: string;
  keyPlaceholder?: string;
  valuePlaceholder?: string;
  /** Keys are fixed (path variables): read-only key, no add button. */
  fixedKeys?: boolean;
  addLabel?: string;
}) {
  const set = (i: number, patch: Partial<KeyVal>) => p.mutate((r) => { if (r[i]) Object.assign(r[i], patch); });
  return (
    <div role="group" aria-label={p.label}>
      <For each={p.rows}>{(row, i) => (
        <div class="kv-row f">
          <input type="checkbox" checked={row.enabled} aria-label={`Enable ${row.key || "row"}`} onChange={(e) => set(i(), { enabled: e.currentTarget.checked })} />
          <input type="text" value={row.key} readOnly={p.fixedKeys} placeholder={p.keyPlaceholder ?? "Key"} aria-label="Key" onInput={(e) => set(i(), { key: e.currentTarget.value })} />
          <input type="text" value={row.value} placeholder={p.valuePlaceholder ?? "Value"} aria-label="Value" onInput={(e) => set(i(), { value: e.currentTarget.value })} />
          <button class="btn ghost icon" aria-label={`Delete ${row.key || "row"}`} onClick={() => p.mutate((r) => { r.splice(i(), 1); })}>✕</button>
        </div>
      )}</For>
      <Show when={!p.fixedKeys}>
        <button class="btn small" onClick={() => p.mutate((r) => { r.push({ key: "", value: "", enabled: true }); })}>{p.addLabel ?? "+ Add"}</button>
      </Show>
      <Show when={p.fixedKeys && p.rows.length === 0}>
        <div class="muted">No path variables. Write <span class="mono">:name</span> in a URL segment, e.g. <span class="mono">/users/:id</span>.</div>
      </Show>
    </div>
  );
}
