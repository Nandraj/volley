import { createSignal, Show } from "solid-js";
import { createStore, produce } from "solid-js/store";
import { collections, setCollections } from "../../store";
import type { Auth, Variable } from "../../types";
import { Modal, Tabs } from "../../ui";
import { AuthEditor } from "../rest/AuthEditor";
import { syncTabs } from "../rest/tabsStore";
import { plain, schedulePersist } from "./persist";
import { findContainer } from "./treeOps";
import { VariablesTable } from "./VariablesTable";

type STab = "overview" | "variables" | "auth";

/** Collection or folder settings: name, description, variables, auth. Edits a copy; Save applies it. */
export function SettingsDialog(p: { collectionId: string; folderId: string | null; onClose: () => void }) {
  const target = findContainer(collections, p.folderId ?? p.collectionId);
  const isFolder = p.folderId !== null;
  if (!target) { queueMicrotask(p.onClose); return null; }
  const [s, setS] = createStore<{ name: string; description: string; auth: Auth; variables: Variable[] }>(
    plain({ name: target.name, description: target.description, auth: target.auth, variables: target.variables }),
  );
  const [tab, setTab] = createSignal<STab>("overview");
  const save = () => {
    const v = plain(s);
    setCollections((c) => c.id === p.collectionId, produce((col) => {
      const t = findContainer([col], p.folderId ?? p.collectionId);
      if (!t) return;
      t.name = v.name.trim() || t.name; t.description = v.description; t.auth = v.auth; t.variables = v.variables;
    }));
    schedulePersist(p.collectionId);
    syncTabs();
    p.onClose();
  };
  return (
    <Modal title={`${isFolder ? "Folder" : "Collection"} settings`} width={760} onClose={p.onClose}
      footer={<><button class="btn" onClick={p.onClose}>Cancel</button><button class="btn primary" onClick={save}>Save</button></>}>
      <div class="col" style={{ "min-height": "320px" }}>
        <Tabs value={tab()} onChange={setTab} tabs={[
          { id: "overview", label: "Overview" }, { id: "variables", label: "Variables", badge: s.variables.length || null }, { id: "auth", label: "Auth" },
        ]} />
        <Show when={tab() === "overview"}>
          <label class="col"><span class="field-label">Name</span><input value={s.name} onInput={(e) => setS("name", e.currentTarget.value)} /></label>
          <label class="col"><span class="field-label">Description</span>
            <textarea rows={6} value={s.description} onInput={(e) => setS("description", e.currentTarget.value)} /></label>
        </Show>
        <Show when={tab() === "variables"}>
          <div class="callout info">Use variables as <span class="mono">{"{{name}}"}</span>. Precedence: the selected environment overrides folder variables, which override collection variables.</div>
          <VariablesTable rows={s.variables} mutate={(fn) => setS("variables", produce(fn))} />
        </Show>
        <Show when={tab() === "auth"}>
          <AuthEditor auth={s.auth} setAuth={(a) => setS("auth", a)} mutate={(fn) => setS("auth", produce(fn))} allowInherit={isFolder}
            collectionId={p.collectionId} inheritNote="Uses the auth of the parent folder or collection." />
          <Show when={!isFolder}><div class="muted">Requests and folders set to "Inherit" use this auth.</div></Show>
        </Show>
      </div>
    </Modal>
  );
}
