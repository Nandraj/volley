import { createSignal, For, Show } from "solid-js";
import { uid, variable } from "../../factories";
import type { Variable } from "../../types";
import { copyText } from "../../lib/clipboard";
import { toast } from "../../store";
import type { Mut } from "../rest/mut";

function ValueInput(p: { v: Variable; onInput: (s: string) => void }) {
  const [show, setShow] = createSignal(false);
  return (
    <Show when={p.v.secret} fallback={<input value={p.v.value} placeholder="Value" aria-label="Value" onInput={(e) => p.onInput(e.currentTarget.value)} />}>
      <span class="row" style={{ gap: "4px", "min-width": "0" }}>
        <input class="grow" type={show() ? "text" : "password"} autocomplete="off" value={p.v.value} placeholder="Secret value" aria-label="Secret value" onInput={(e) => p.onInput(e.currentTarget.value)} />
        <button class="btn small" type="button" aria-pressed={show()} onClick={() => setShow(!show())}>{show() ? "Hide" : "Show"}</button>
      </span>
    </Show>
  );
}

/** `vault`: every row is a secret and gets a button that copies its `{{vault:name}}` reference. */
export function VariablesTable(p: { rows: Variable[]; mutate: Mut<Variable[]>; vault?: boolean }) {
  const set = (i: number, patch: Partial<Variable>) => p.mutate((r) => {
    const v = r[i];
    if (!v) return;
    Object.assign(v, patch);
    if (p.vault) v.secret = true;
    if (v.secret && !v.secretRef) v.secretRef = uid();
  });
  return (
    <div role="group" aria-label="Variables">
      <For each={p.rows}>{(v, i) => (
        <div class={`kv-row var ${p.vault ? "vault" : ""}`}>
          <input type="checkbox" checked={v.enabled} aria-label="Enable variable" onChange={(e) => set(i(), { enabled: e.currentTarget.checked })} />
          <input value={v.key} placeholder="Name" aria-label="Variable name" onInput={(e) => set(i(), { key: e.currentTarget.value })} />
          <ValueInput v={v} onInput={(s) => set(i(), { value: s })} />
          <Show when={!p.vault} fallback={
            <button class="btn small" disabled={!v.key.trim()} title={`Copy {{vault:${v.key.trim()}}}`} onClick={async () => toast((await copyText(`{{vault:${v.key.trim()}}}`)) ? "Reference copied" : "Copy failed", "info", 1500)}>Copy ref</button>
          }>
            <label class="row" style={{ gap: "4px" }}><input type="checkbox" checked={v.secret} onChange={(e) => set(i(), { secret: e.currentTarget.checked })} />secret</label>
          </Show>
          <button class="btn ghost icon" aria-label={`Delete variable ${v.key}`} onClick={() => p.mutate((r) => { r.splice(i(), 1); })}>✕</button>
        </div>
      )}</For>
      <button class="btn small" onClick={() => p.mutate((r) => { r.push(variable("", "", p.vault)); })}>{p.vault ? "+ Add secret" : "+ Add variable"}</button>
    </div>
  );
}
