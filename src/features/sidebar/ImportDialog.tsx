import { createSignal, For, onMount, Show } from "solid-js";
import { api, errMsg } from "../../api";
import { baseName } from "../../lib/format";
import { refreshCollections, refreshEnvironments, toast } from "../../store";
import type { Decision, Preview, PreviewItem } from "../../types";
import { Modal } from "../../ui";
import { WarningList } from "./WarningList";

type Action = Decision["action"];

export function ImportDialog(props: { paths: string[]; onClose: () => void }) {
  const [preview, setPreview] = createSignal<Preview | null>(null);
  const [loadError, setLoadError] = createSignal<string | null>(null);
  const [commitError, setCommitError] = createSignal<string | null>(null);
  const [busy, setBusy] = createSignal(true);
  const [choice, setChoice] = createSignal<Record<number, Action>>({});

  onMount(async () => {
    try {
      const pv = await api.importPreview(props.paths);
      setPreview(pv);
      const init: Record<number, Action> = {};
      pv.items.forEach((it, i) => { if (it.conflictId) init[i] = "keepBoth"; });
      setChoice(init);
    } catch (e) { setLoadError(errMsg(e)); }
    finally { setBusy(false); }
  });

  const actionOf = (i: number, it: PreviewItem): Action => (it.kind === "error" ? "skip" : choice()[i] ?? "keepBoth");
  const importable = () => (preview()?.items ?? []).filter((it, i) => it.kind !== "error" && actionOf(i, it) !== "skip").length;
  const commit = async () => {
    const pv = preview();
    if (!pv) return;
    setBusy(true); setCommitError(null);
    try {
      const decisions: Decision[] = pv.items.map((it, i) => ({ index: i, action: actionOf(i, it) }));
      const r = await api.importCommit(pv.previewId, decisions);
      await Promise.all([refreshCollections(), refreshEnvironments()]);
      const parts = [r.collections ? `${r.collections} collection${r.collections === 1 ? "" : "s"}` : "", r.environments ? `${r.environments} environment${r.environments === 1 ? "" : "s"}` : ""].filter(Boolean);
      toast(`Imported ${parts.join(" and ") || "nothing"}`, "success");
      props.onClose();
    } catch (e) {
      setCommitError(errMsg(e));
      setBusy(false);
    }
  };

  return (
    <Modal title="Import" width={680} onClose={props.onClose} closeOnBackdrop={false}
      footer={<>
        <button class="btn" onClick={props.onClose}>Cancel</button>
        <button class="btn primary" disabled={busy() || importable() === 0} onClick={() => void commit()}>
          {busy() && preview() ? "Importing…" : importable() ? `Import ${importable()} item${importable() === 1 ? "" : "s"}` : "Import"}
        </button>
      </>}>
      <div class="col">
        <Show when={busy() && !preview() && !loadError()}><div class="muted">Reading {props.paths.length} file{props.paths.length === 1 ? "" : "s"}…</div></Show>
        <Show when={loadError()}><div class="callout error" role="alert"><b>Could not read the files.</b><div class="selectable">{loadError()}</div></div></Show>
        <Show when={commitError()}><div class="callout error" role="alert"><b>Import failed. Nothing was changed.</b><div class="selectable" style={{ "white-space": "pre-wrap" }}>{commitError()}</div></div></Show>
        <For each={preview()?.items ?? []}>{(it, i) => (
          <div class={`import-card ${it.kind === "error" ? "bad" : ""}`}>
            <div class="row">
              <b class="ellipsis grow" title={it.fileName}>{baseName(it.fileName)}</b>
              <span class={`chip ${it.kind === "error" ? "error" : "passed"}`}>{it.kind === "collection" ? "Collection" : it.kind === "environment" ? "Environment" : "Error"}</span>
            </div>
            <Show when={it.kind !== "error"}>
              <div style={{ margin: "4px 0" }}><b>{it.name}</b>
                <span class="muted"> {it.kind === "collection" ? `${it.folders} folder${it.folders === 1 ? "" : "s"}, ${it.requests} request${it.requests === 1 ? "" : "s"}, ` : ""}{it.variables} variable{it.variables === 1 ? "" : "s"}</span></div>
            </Show>
            <Show when={it.error}><div class="callout error selectable" role="alert" style={{ "white-space": "pre-wrap" }}>{it.error}<div class="muted">This file will be skipped.</div></div></Show>
            <Show when={it.conflictId}>
              <fieldset style={{ border: "1px solid var(--border)", "border-radius": "6px", margin: "6px 0" }}>
                <legend class="warn">A {it.kind} named "{it.name}" already exists</legend>
                <div class="row wrap">
                  <For each={[["replace", "Replace the existing one"], ["keepBoth", "Keep both (import as a copy)"], ["skip", "Skip this file"]] as [Action, string][]}>{([val, label]) => (
                    <label class="row" style={{ gap: "4px" }}>
                      <input type="radio" name={`conflict-${i()}`} checked={actionOf(i(), it) === val} onChange={() => setChoice((c) => ({ ...c, [i()]: val }))} />{label}
                    </label>
                  )}</For>
                </div>
                <Show when={actionOf(i(), it) === "replace"}><div class="err" style={{ "padding-bottom": "4px" }}>The existing {it.kind} and its contents will be overwritten.</div></Show>
              </fieldset>
            </Show>
            <Show when={it.warnings.length}>
              <details>
                <summary style={{ cursor: "pointer" }}>{it.warnings.length} warning{it.warnings.length === 1 ? "" : "s"}</summary>
                <WarningList warnings={it.warnings} />
              </details>
            </Show>
          </div>
        )}</For>
      </div>
    </Modal>
  );
}
