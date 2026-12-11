import { createSignal } from "solid-js";
import { api } from "../../api";
import { Modal } from "../../ui";
import { fail, toast } from "../../store";
import { updateDraft } from "./tabsStore";

export function CurlImportDialog(p: { tabKey: string; onClose: () => void }) {
  const [text, setText] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const go = async () => {
    setBusy(true);
    try {
      const r = await api.curlParse(text());
      updateDraft(p.tabKey, (d) => {
        Object.assign(d, { ...r, id: d.id, name: d.name, description: d.description, assertions: d.assertions });
      });
      toast("Request filled from cURL", "success", 2000);
      p.onClose();
    } catch (e) { fail(e, "Could not parse cURL: "); }
    finally { setBusy(false); }
  };
  return (
    <Modal title="Import cURL" width={640} onClose={p.onClose}
      footer={<><button class="btn" onClick={p.onClose}>Cancel</button><button class="btn primary" disabled={busy() || !text().trim()} onClick={go}>Import</button></>}>
      <p class="muted" style={{ "margin-top": "0" }}>Paste a cURL command. It replaces the method, URL, headers and body of this request.</p>
      <textarea autofocus rows={9} style={{ width: "100%", "font-family": "var(--mono)" }} placeholder={"curl -X POST https://api.example.com/items \\\n  -H 'Content-Type: application/json' \\\n  -d '{\"name\":\"x\"}'"}
        value={text()} onInput={(e) => setText(e.currentTarget.value)} aria-label="cURL command" />
    </Modal>
  );
}
