import { createSignal, For, Show } from "solid-js";
import { createStore, produce, unwrap } from "solid-js/store";
import { save } from "@tauri-apps/plugin-dialog";
import { api } from "../../api";
import { uid } from "../../factories";
import { activeEnvId, chooseEnv, environments, fail, pickImportFiles, refreshEnvironments, toast } from "../../store";
import type { Environment, Warning } from "../../types";
import { confirmDialog, Modal, promptDialog } from "../../ui";
import { ExportOptionsDialog, ExportResultDialog } from "./ExportDialogs";
import { plain } from "./persist";
import { VariablesTable } from "./VariablesTable";

export function EnvManagerDialog(props: { onClose: () => void }) {
  const [selId, setSelId] = createSignal<string | null>(environments[0]?.id ?? null);
  const [draft, setDraft] = createStore<{ env: Environment | null }>({ env: null });
  const [dirty, setDirty] = createSignal(false);
  const [exporting, setExporting] = createSignal(false);
  const [result, setResult] = createSignal<{ path: string; warnings: Warning[] } | null>(null);

  const load = (id: string | null) => {
    const e = environments.find((x) => x.id === id);
    setDraft("env", e ? plain(e) : null);
    setDirty(false);
  };
  load(selId());
  const select = async (id: string) => {
    if (dirty() && !(await confirmDialog("Discard unsaved changes to this environment?", { ok: "Discard", danger: true }))) return;
    setSelId(id); load(id);
  };
  const create = async () => {
    const name = (await promptDialog("New environment", "New environment", "Create"))?.trim();
    if (!name) return;
    const env: Environment = { id: uid(), name, variables: [] };
    try { await api.saveEnvironment(env); await refreshEnvironments(); setSelId(env.id); load(env.id); } catch (e) { fail(e); }
  };
  const rename = async () => {
    const cur = draft.env;
    if (!cur) return;
    const name = (await promptDialog("Rename environment", cur.name))?.trim();
    if (name) { setDraft("env", "name", name); setDirty(true); }
  };
  const remove = async () => {
    const cur = draft.env;
    if (!cur || !(await confirmDialog(`Delete environment "${cur.name}"?`, { title: "Delete environment", ok: "Delete", danger: true }))) return;
    try {
      await api.deleteEnvironment(cur.id);
      if (activeEnvId() === cur.id) chooseEnv(null);
      await refreshEnvironments();
      const next = environments[0]?.id ?? null;
      setSelId(next); load(next);
    } catch (e) { fail(e); }
  };
  const saveEnv = async (): Promise<boolean> => {
    const cur = draft.env;
    if (!cur) return false;
    try { await api.saveEnvironment(plain(unwrap(cur))); await refreshEnvironments(); setDirty(false); toast("Environment saved", "success", 1500); return true; }
    catch (e) { fail(e, "Could not save: "); return false; }
  };
  const doExport = async (includeSecrets: boolean) => {
    const cur = draft.env;
    if (!cur) return;
    try {
      if (dirty() && !(await saveEnv())) return;
      const path = await save({ defaultPath: `${cur.name.replace(/[\\/:*?"<>|]/g, "_")}.environment.json`, filters: [{ name: "Environment (JSON)", extensions: ["json"] }] });
      if (!path) return;
      const out = await api.exportEnvironment({ envId: cur.id, includeSecrets, path });
      setResult({ path: out.path || path, warnings: out.warnings });
    } catch (e) { fail(e, "Export failed: "); }
  };
  return (
    <Modal title="Environments" width={860} onClose={props.onClose} closeOnBackdrop={false}
      footer={<><button class="btn" onClick={props.onClose}>Close</button></>}>
      <div class="row" style={{ "align-items": "stretch", "min-height": "340px" }}>
        <div class="col" style={{ width: "220px", flex: "none", "border-right": "1px solid var(--border)", "padding-right": "10px" }}>
          <div class="row"><button class="btn small" onClick={() => void create()}>New environment</button></div>
          <div class="row"><button class="btn small" onClick={() => void pickImportFiles()}>Import environment…</button></div>
          <For each={environments} fallback={<div class="muted">No environments yet.</div>}>{(e) => (
            <button class={`btn ${selId() === e.id ? "primary" : "ghost"}`} style={{ "text-align": "left" }} aria-pressed={selId() === e.id} onClick={() => void select(e.id)}>
              {e.name}{activeEnvId() === e.id ? " (active)" : ""}
            </button>
          )}</For>
        </div>
        <div class="col grow" style={{ "min-width": "0" }}>
          <Show when={draft.env} fallback={<div class="muted">Create or select an environment to edit its variables.</div>}>{(env) => (
            <>
              <div class="row wrap">
                <h3 class="grow ellipsis">{env().name}{dirty() ? " •" : ""}</h3>
                <button class="btn small" onClick={() => void rename()}>Rename</button>
                <button class="btn small" onClick={() => chooseEnv(env().id)} disabled={activeEnvId() === env().id}>Use this environment</button>
                <button class="btn small" onClick={() => setExporting(true)}>Export environment…</button>
                <button class="btn small danger" onClick={() => void remove()}>Delete</button>
              </div>
              <div class="callout info">Variables are used as <span class="mono">{"{{name}}"}</span>. The selected environment overrides collection (and folder) variables with the same name. Secret values are stored in the OS keychain.</div>
              <VariablesTable rows={env().variables} mutate={(fn) => { setDraft("env", produce((x) => { if (x) fn(x.variables); })); setDirty(true); }} />
              <div class="row"><div class="grow" /><button class="btn primary" disabled={!dirty()} onClick={() => void saveEnv()}>Save</button></div>
            </>
          )}</Show>
        </div>
      </div>
      <Show when={exporting()}>
        <ExportOptionsDialog title="Export environment" what={draft.env?.name ?? ""} onCancel={() => setExporting(false)} onConfirm={(inc) => { setExporting(false); void doExport(inc); }} />
      </Show>
      <Show when={result()}>{(r) => <ExportResultDialog path={r().path} warnings={r().warnings} onClose={() => setResult(null)} />}</Show>
    </Modal>
  );
}
