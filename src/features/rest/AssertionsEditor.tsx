import { createSignal, For, Show } from "solid-js";
import { newAssertion } from "../../factories";
import type { Assertion, AssertionKind, AssertionResult } from "../../types";
import type { Mut } from "./mut";

const KINDS: { id: AssertionKind["kind"]; label: string }[] = [
  { id: "statusEquals", label: "Status equals" },
  { id: "responseTimeUnder", label: "Response time under (ms)" },
  { id: "headerPresent", label: "Header present" },
  { id: "jsonPathEquals", label: "JSON path equals" },
  { id: "jsonPathContains", label: "JSON path contains" },
  { id: "jsonPathExists", label: "JSON path exists" },
];
const label = (k: string) => KINDS.find((x) => x.id === k)?.label ?? k;

export function AssertionsEditor(p: { assertions: Assertion[]; mutate: Mut<Assertion[]>; results?: AssertionResult[] }) {
  const [kind, setKind] = createSignal<AssertionKind["kind"]>("statusEquals");
  const set = (id: string, patch: Record<string, unknown>) => p.mutate((l) => { const a = l.find((x) => x.id === id); if (a) Object.assign(a, patch); });
  const res = (id: string) => p.results?.find((r) => r.id === id);
  const str = (a: Assertion, k: string): string => String((a as unknown as Record<string, unknown>)[k] ?? "");
  const Text = (a: Assertion, k: string, ph: string, cls = "") => (
    <input class={cls} style={{ width: "100%" }} value={str(a, k)} placeholder={ph} aria-label={ph} onInput={(e) => set(a.id, { [k]: e.currentTarget.value })} />
  );
  const Num = (a: Assertion, k: string, ph: string) => (
    <input type="number" style={{ width: "100%" }} value={str(a, k)} placeholder={ph} aria-label={ph} onInput={(e) => set(a.id, { [k]: Number(e.currentTarget.value) })} />
  );
  return (
    <div class="col">
      <div class="muted">Assertions are simple checks, no code. They run after every send and in Run all.</div>
      <For each={p.assertions}>{(a) => (
        <div class="kv-row asrt">
          <input type="checkbox" checked={a.enabled} aria-label="Enable assertion" onChange={(e) => set(a.id, { enabled: e.currentTarget.checked })} />
          <span>{label(a.kind)}</span>
          <div class="row" style={{ gap: "6px" }}>
            <Show when={a.kind === "statusEquals"}>{Num(a, "value", "Status code")}</Show>
            <Show when={a.kind === "responseTimeUnder"}>{Num(a, "ms", "Milliseconds")}</Show>
            <Show when={a.kind === "headerPresent"}>{Text(a, "name", "Header name")}</Show>
            <Show when={a.kind === "jsonPathEquals" || a.kind === "jsonPathContains"}>{Text(a, "path", "$.path", "mono")}{Text(a, "value", "Expected value")}</Show>
            <Show when={a.kind === "jsonPathExists"}>{Text(a, "path", "$.path", "mono")}</Show>
            <Show when={res(a.id)}>{(r) => <span class={`chip ${r().passed ? "passed" : "failed"}`} title={r().message}>{r().passed ? "pass" : "fail"}</span>}</Show>
          </div>
          <button class="btn ghost icon" aria-label="Delete assertion" onClick={() => p.mutate((l) => { const i = l.findIndex((x) => x.id === a.id); if (i >= 0) l.splice(i, 1); })}>✕</button>
          <Show when={res(a.id) && !res(a.id)!.passed}><div style={{ "grid-column": "2 / 4" }} class="err">{res(a.id)!.message}</div></Show>
        </div>
      )}</For>
      <div class="row">
        <select value={kind()} aria-label="Assertion type" onChange={(e) => setKind(e.currentTarget.value as AssertionKind["kind"])}>
          <For each={KINDS}>{(k) => <option value={k.id}>{k.label}</option>}</For>
        </select>
        <button class="btn small" onClick={() => p.mutate((l) => { l.push(newAssertion(kind())); })}>+ Add assertion</button>
      </div>
    </div>
  );
}
