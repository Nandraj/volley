import { For, Show } from "solid-js";
import type { Warning } from "../../types";

const KIND_LABEL: Record<string, string> = {
  script: "Scripts (kept, never run)", auth: "Authentication", unsupported: "Unsupported features", "missing-file": "Missing files",
  secret: "Secrets", "file-path": "File paths", body: "Body",
};
export function groupWarnings(ws: Warning[]): [string, Warning[]][] {
  const m = new Map<string, Warning[]>();
  for (const w of ws) { const a = m.get(w.kind); if (a) a.push(w); else m.set(w.kind, [w]); }
  return [...m.entries()];
}
export function WarningList(p: { warnings: Warning[]; open?: boolean }) {
  return (
    <Show when={p.warnings.length}>
      <div class="col" style={{ gap: "4px" }}>
        <For each={groupWarnings(p.warnings)}>{([kind, list]) => (
          <details open={p.open}>
            <summary class="warn" style={{ cursor: "pointer" }}>{KIND_LABEL[kind] ?? kind} ({list.length})</summary>
            <ul class="selectable" style={{ margin: "4px 0 4px 18px", padding: "0" }}>
              <For each={list}>{(w) => <li><Show when={w.path}><span class="muted mono">{w.path}: </span></Show>{w.message}</li>}</For>
            </ul>
          </details>
        )}</For>
      </div>
    </Show>
  );
}
