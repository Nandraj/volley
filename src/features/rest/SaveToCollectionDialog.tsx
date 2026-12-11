import { createSignal, For, Show } from "solid-js";
import { Modal } from "../../ui";
import { collections, toast } from "../../store";
import type { Collection, Node } from "../../types";
import { getTab, saveTabToCollection } from "./tabsStore";

interface Dest { value: string; label: string }
function destinations(): Dest[] {
  const out: Dest[] = [];
  const walk = (c: Collection, nodes: Node[], prefix: string) => {
    for (const n of nodes) if (n.type === "folder") {
      out.push({ value: `${c.id}|${n.id}`, label: `${prefix}${n.name}` });
      walk(c, n.children, `${prefix}${n.name} / `);
    }
  };
  for (const c of collections) {
    out.push({ value: `${c.id}|`, label: c.name });
    walk(c, c.children, `${c.name} / `);
  }
  return out;
}

export function SaveToCollectionDialog(p: { tabKey: string; onClose: () => void }) {
  const dests = destinations();
  const [sel, setSel] = createSignal(dests[0]?.value ?? "");
  const ok = () => {
    const [cid, fid] = sel().split("|");
    if (saveTabToCollection(p.tabKey, cid, fid || null)) { toast(`Saved "${getTab(p.tabKey)?.draft.name ?? "request"}"`, "success", 2000); p.onClose(); }
  };
  return (
    <Modal title="Save to collection" width={460} onClose={p.onClose}
      footer={<><button class="btn" onClick={p.onClose}>Cancel</button><button class="btn primary" disabled={!sel()} onClick={ok}>Save</button></>}>
      <Show when={dests.length} fallback={<p class="muted">There are no collections yet. Create one from the sidebar first.</p>}>
        <label class="col">
          <span class="muted">Collection or folder</span>
          <select value={sel()} onChange={(e) => setSel(e.currentTarget.value)}>
            <For each={dests}>{(d) => <option value={d.value}>{d.label}</option>}</For>
          </select>
        </label>
      </Show>
    </Modal>
  );
}
