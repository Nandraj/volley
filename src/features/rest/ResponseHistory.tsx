import { createSignal, For, onMount, Show } from "solid-js";
import { api } from "../../api";
import { fmtBytes, fmtDateTime, fmtMs, statusClass } from "../../lib/format";
import { chooseSaveByDefault, fail, saveByDefault } from "../../store";
import type { StoredMeta } from "../../types";
import { confirmDialog, Modal } from "../../ui";
import { getTab, stopViewing, viewStored } from "./tabsStore";

/** Every response kept for one request, newest first. */
export function ResponseHistory(p: { tabKey: string; onClose: () => void }) {
  const tab = () => getTab(p.tabKey);
  const [items, setItems] = createSignal<StoredMeta[]>([]);
  const [loading, setLoading] = createSignal(true);
  const [limit, setLimit] = createSignal(50);
  const load = async () => {
    const t = tab();
    if (!t) return;
    try { setItems(await api.responseList(t.draft.id, 500)); } catch (e) { fail(e, "Could not load saved responses: "); }
    setLoading(false);
  };
  onMount(async () => {
    void load();
    const v = Number(await api.getSetting("responseHistoryLimit"));
    if (v > 0) setLimit(v);
  });
  const open = async (m: StoredMeta) => { await viewStored(p.tabKey, m); p.onClose(); };
  const remove = async (m: StoredMeta) => {
    try {
      await api.responseDelete(m.id);
      if (tab()?.viewing?.id === m.id) stopViewing(p.tabKey);
      await load();
    } catch (e) { fail(e); }
  };
  const clear = async () => {
    const t = tab();
    if (!t || !(await confirmDialog("Delete every saved response of this request?", { title: "Delete saved responses", ok: "Delete", danger: true }))) return;
    try { await api.responseClear(t.draft.id); stopViewing(p.tabKey); await load(); } catch (e) { fail(e); }
  };
  const setLimitSaved = (n: number) => {
    const v = Math.max(1, Math.min(500, Math.round(n) || 50));
    setLimit(v);
    void api.setSetting("responseHistoryLimit", String(v));
  };
  return (
    <Modal title={`Saved responses: ${tab()?.draft.name || "Untitled"}`} width={760} onClose={p.onClose}
      footer={<><button class="btn danger" disabled={!items().length} onClick={() => void clear()}>Delete all</button><div class="grow" /><button class="btn" onClick={p.onClose}>Close</button></>}>
      <div class="col" style={{ "min-height": "260px" }}>
        <div class="row wrap" style={{ gap: "12px" }}>
          <label class="row" style={{ gap: "4px" }}><input type="checkbox" checked={saveByDefault()} onChange={(e) => chooseSaveByDefault(e.currentTarget.checked)} />Save responses for every request by default</label>
          <label class="row" style={{ gap: "4px" }}>Keep the last <input type="number" min="1" max="500" style={{ width: "70px" }} value={limit()} onChange={(e) => setLimitSaved(Number(e.currentTarget.value))} /> per request</label>
        </div>
        <div class="muted">Use the "Save responses" box in the response pane to turn saving on or off for this request. Saved responses stay on this machine and are reloaded when you reopen Volley.</div>
        <Show when={!loading()} fallback={<div class="muted">Loading…</div>}>
          <Show when={items().length} fallback={<div class="muted" style={{ padding: "12px 0" }}>Nothing saved for this request yet. Send it with "Save responses" ticked, or press "Keep this response" on a result.</div>}>
            <div style={{ "max-height": "380px", overflow: "auto" }}>
              <table class="table"><thead><tr><th>When</th><th>Status</th><th>Time</th><th>Size</th><th /></tr></thead>
                <tbody><For each={items()}>{(m) => (
                  <tr>
                    <td>{fmtDateTime(m.ts)}</td>
                    <td><Show when={m.status !== null} fallback="–"><span class={`pill ${statusClass(m.status)}`}>{m.status}</span></Show></td>
                    <td>{m.durationMs === null ? "–" : fmtMs(m.durationMs)}</td>
                    <td>{m.size === null ? "–" : fmtBytes(m.size)}</td>
                    <td style={{ "text-align": "right", "white-space": "nowrap" }}>
                      <button class="btn small" onClick={() => void open(m)}>View</button>{" "}
                      <button class="btn small danger" aria-label="Delete this saved response" onClick={() => void remove(m)}>Delete</button>
                    </td>
                  </tr>
                )}</For></tbody></table>
            </div>
          </Show>
        </Show>
      </div>
    </Modal>
  );
}
