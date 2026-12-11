import { createSignal, Show } from "solid-js";
import { Modal } from "../../ui";
import type { Warning } from "../../types";
import { WarningList } from "./WarningList";

export function ExportOptionsDialog(p: { title: string; what: string; onCancel: () => void; onConfirm: (includeSecrets: boolean) => void }) {
  const [inc, setInc] = createSignal(false);
  return (
    <Modal title={p.title} width={500} onClose={p.onCancel}
      footer={<><button class="btn" onClick={p.onCancel}>Cancel</button><button class="btn primary" onClick={() => p.onConfirm(inc())}>Choose file…</button></>}>
      <div class="col">
        <div>Exporting <b>{p.what}</b>. How should secret values (tokens, passwords) be handled?</div>
        <label class="row" style={{ "align-items": "flex-start" }}>
          <input type="radio" name="secrets" checked={!inc()} onChange={() => setInc(false)} />
          <span><b>Exclude secrets</b> (recommended)<br /><span class="muted">Secret values are replaced with empty placeholders.</span></span>
        </label>
        <label class="row" style={{ "align-items": "flex-start" }}>
          <input type="radio" name="secrets" checked={inc()} onChange={() => setInc(true)} />
          <span><b>Include secrets</b><br /><span class="muted">Values are written in plain text.</span></span>
        </label>
        <Show when={inc()}>
          <div class="callout error" role="alert"><b>Warning:</b> the file will contain passwords and tokens in plain text. Anyone who can read the file can use them. Do not share or commit it.</div>
        </Show>
      </div>
    </Modal>
  );
}

export function ExportResultDialog(p: { path: string; warnings: Warning[]; onClose: () => void }) {
  return (
    <Modal title="Export finished" width={560} onClose={p.onClose} footer={<button class="btn primary" onClick={p.onClose}>OK</button>}>
      <div class="col">
        <div>Saved to <span class="mono selectable" style={{ "word-break": "break-all" }}>{p.path}</span></div>
        <Show when={p.warnings.length} fallback={<div class="muted">No warnings.</div>}>
          <div class="callout"><b>Please note</b><WarningList warnings={p.warnings} open /></div>
        </Show>
      </div>
    </Modal>
  );
}
