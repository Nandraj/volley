import { createSignal, Show } from "solid-js";
import { createStore, produce, unwrap } from "solid-js/store";
import { api } from "../../api";
import { fail, refreshShared, shared, toast } from "../../store";
import type { Shared } from "../../types";
import { Modal, Tabs } from "../../ui";
import { plain } from "./persist";
import { VariablesTable } from "./VariablesTable";

type VTab = "vault" | "globals";

/** Values shared by every collection and environment: secrets in the vault, plain values in globals. */
export function VaultDialog(p: { onClose: () => void }) {
  const [tab, setTab] = createSignal<VTab>("vault");
  const [draft, setDraft] = createStore<Shared>(plain(shared));
  const [dirty, setDirty] = createSignal(false);
  const dupes = () => {
    const seen = new Set<string>(), dup = new Set<string>();
    for (const v of draft.vault) { const k = v.key.trim(); if (!k) continue; if (seen.has(k)) dup.add(k); seen.add(k); }
    return [...dup];
  };
  const save = async (): Promise<boolean> => {
    try {
      await api.saveShared(plain(unwrap(draft)));
      await refreshShared();
      setDraft(plain(shared));
      setDirty(false);
      toast("Saved", "success", 1500);
      return true;
    } catch (e) { fail(e, "Could not save: "); return false; }
  };
  const close = async () => {
    if (dirty() && !(await save())) return;
    p.onClose();
  };
  return (
    <Modal title="Vault and global variables" width={820} onClose={() => void close()} closeOnBackdrop={false}
      footer={<><button class="btn" onClick={p.onClose}>{dirty() ? "Discard and close" : "Close"}</button><button class="btn primary" disabled={!dirty()} onClick={() => void save()}>Save</button></>}>
      <div class="col" style={{ "min-height": "320px" }}>
        <Tabs value={tab()} onChange={setTab} tabs={[
          { id: "vault", label: "Vault", badge: draft.vault.length || null }, { id: "globals", label: "Globals", badge: draft.globals.length || null },
        ]} />
        <Show when={tab() === "vault"}>
          <div class="callout info">
            Keep tokens and passwords here once and use them in any collection or environment as <span class="mono">{"{{vault:name}}"}</span>,
            for example a Bearer token set to <span class="mono">{"{{vault:auth_token}}"}</span>. Values live in the OS keychain, never in collections or exports, and are masked in logs.
          </div>
          <Show when={dupes().length}><div class="callout">Two entries are named {dupes().map((d) => `"${d}"`).join(", ")}. Only the last one is used.</div></Show>
          <VariablesTable vault rows={draft.vault} mutate={(fn) => { setDraft("vault", produce(fn)); setDirty(true); }} />
        </Show>
        <Show when={tab() === "globals"}>
          <div class="callout info">
            Global variables work in every collection and environment as <span class="mono">{"{{name}}"}</span>. A variable with the same name in a folder, collection or the selected environment wins over the global one.
            Tick "secret" to keep a value in the keychain.
          </div>
          <VariablesTable rows={draft.globals} mutate={(fn) => { setDraft("globals", produce(fn)); setDirty(true); }} />
        </Show>
      </div>
    </Modal>
  );
}
