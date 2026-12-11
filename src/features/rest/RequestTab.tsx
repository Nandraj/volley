import { createEffect, createMemo, createSignal, For, Show, untrack } from "solid-js";
import { api } from "../../api";
import { copyText } from "../../lib/clipboard";
import { METHODS } from "../../factories";
import { Tabs } from "../../ui";
import { collections, fail, openLoadTest, toast } from "../../store";
import type { Auth, Body } from "../../types";
import { plain } from "../sidebar/persist";
import { describeAuth, inheritedAuth } from "../sidebar/treeOps";
import { AssertionsEditor } from "./AssertionsEditor";
import { AuthEditor } from "./AuthEditor";
import { BodyEditor } from "./BodyEditor";
import { CurlImportDialog } from "./CurlImportDialog";
import { KeyValueTable } from "./KeyValueTable";
import { ResponsePane } from "./ResponsePane";
import { SaveToCollectionDialog } from "./SaveToCollectionDialog";
import { composeUrl, normalizeUrlText, splitUrlInput, syncPathVars } from "./urlParams";
import { cancelTab, getTab, saveTab, sendTab, setSub, stripType, tabDirty, updateDraft, type SubTab } from "./tabsStore";

export const [saveDialogFor, setSaveDialogFor] = createSignal<string | null>(null);

/** Cmd/Ctrl+S: save to the collection, or ask where to save an unsaved tab. */
export function saveOrAsk(key: string): void {
  const t = getTab(key);
  if (!t) return;
  if (t.collectionId) { if (saveTab(key)) toast("Saved", "success", 1200); }
  else setSaveDialogFor(key);
}

export function RequestTab(p: { tabKey: string }) {
  const key = p.tabKey;
  const t = () => getTab(key)!;
  const [curl, setCurl] = createSignal(false);
  const [urlText, setUrlText] = createSignal(composeUrl(t().draft.url, t().draft.query));
  createEffect(() => {
    const c = composeUrl(t().draft.url, t().draft.query);
    untrack(() => { if (normalizeUrlText(urlText(), t().draft.query) !== c) setUrlText(c); });
  });
  const onUrl = (v: string) => {
    setUrlText(v);
    const s = splitUrlInput(v, plain(t().draft.query));
    updateDraft(key, (d) => { d.url = s.url; d.query = s.query; d.pathVars = syncPathVars(s.url, plain(d.pathVars)); });
  };
  const inherited = createMemo(() => {
    const cid = t().collectionId;
    const col = cid ? collections.find((c) => c.id === cid) ?? null : null;
    const r = inheritedAuth(col, t().draft.id);
    return r.auth ? `Inherited: ${describeAuth(r.auth)} from ${r.source}.` : `Inherited from ${r.source}: no auth is applied.`;
  });
  const copyCurl = async () => {
    try { toast((await copyText(await api.curlExport(stripType(t().draft)))) ? "cURL command copied" : "Copy failed", "info", 1800); }
    catch (e) { fail(e, "Could not build cURL: "); }
  };
  const subs = (): { id: SubTab; label: string; badge?: string | number | null }[] => {
    const d = t().draft;
    const n = (a: { enabled: boolean }[]) => { const c = a.filter((x) => x.enabled).length; return c || null; };
    return [
      { id: "params", label: "Params", badge: n(d.query) },
      { id: "headers", label: "Headers", badge: n(d.headers) },
      { id: "body", label: "Body", badge: d.body.mode === "none" ? null : "•" },
      { id: "auth", label: "Auth", badge: d.auth.type === "inherit" || d.auth.type === "none" ? null : "•" },
      { id: "assertions", label: "Assertions", badge: d.assertions.length || null },
      ...(d.scripts.length ? [{ id: "scripts" as SubTab, label: "Scripts", badge: d.scripts.length }] : []),
      { id: "docs", label: "Docs" },
    ];
  };
  const mutBody = (fn: (b: Body) => void) => updateDraft(key, (d) => fn(d.body));
  const mutAuth = (fn: (a: Auth) => void) => updateDraft(key, (d) => fn(d.auth));
  return (
    <div class="rest-body">
      <div class="row wrap">
        <input class="grow" value={t().draft.name} aria-label="Request name" placeholder="Request name" style={{ "font-weight": "600" }} onInput={(e) => updateDraft(key, (d) => { d.name = e.currentTarget.value; })} />
        <button class="btn" disabled={!tabDirty(t()) && !!t().collectionId} onClick={() => saveOrAsk(key)} title="Save (Ctrl/Cmd+S)">{t().collectionId ? "Save" : "Save to collection…"}</button>
        <button class="btn" onClick={copyCurl}>Copy as cURL</button>
        <button class="btn" onClick={() => setCurl(true)}>Import cURL…</button>
        <button class="btn" onClick={() => openLoadTest(t().collectionId, stripType(t().draft))}>Load test this request</button>
      </div>
      <Show when={t().draft.cannotRun?.length}>
        <div class="callout"><b>Cannot run:</b> {t().draft.cannotRun!.join("; ")}</div>
      </Show>
      <div class="reqline">
        <select value={t().draft.method} aria-label="HTTP method" class={`method ${t().draft.method}`} onChange={(e) => updateDraft(key, (d) => { d.method = e.currentTarget.value; })}>
          <For each={METHODS}>{(m) => <option value={m}>{m}</option>}</For>
          <Show when={!(METHODS as readonly string[]).includes(t().draft.method)}><option value={t().draft.method}>{t().draft.method}</option></Show>
        </select>
        <input class="url" value={urlText()} placeholder="https://api.example.com/path?query=1  (use {{variables}} and :pathVars)" aria-label="Request URL" spellcheck={false} onInput={(e) => onUrl(e.currentTarget.value)} />
        <Show when={!t().sending} fallback={<button class="btn danger" onClick={() => cancelTab(key)}>Cancel</button>}>
          <button class="btn primary" onClick={() => void sendTab(key)} title="Send (Ctrl/Cmd+Enter)">Send</button>
        </Show>
      </div>
      <div class="split">
        <div class="pane">
          <Tabs tabs={subs()} value={t().sub} onChange={(s) => setSub(key, s)} />
          <div class={`pane-body ${t().sub === "body" ? "fill" : ""}`}>
            <Show when={t().sub === "params"}>
              <div class="col">
                <div class="field-label">Query parameters</div>
                <KeyValueTable label="Query parameters" rows={t().draft.query} mutate={(fn) => updateDraft(key, (d) => fn(d.query))} keyPlaceholder="Parameter" addLabel="+ Add parameter" />
                <div class="field-label">Path variables</div>
                <KeyValueTable label="Path variables" fixedKeys rows={t().draft.pathVars} mutate={(fn) => updateDraft(key, (d) => fn(d.pathVars))} />
              </div>
            </Show>
            <Show when={t().sub === "headers"}>
              <KeyValueTable label="Headers" rows={t().draft.headers} mutate={(fn) => updateDraft(key, (d) => fn(d.headers))} keyPlaceholder="Header" addLabel="+ Add header" />
            </Show>
            <Show when={t().sub === "body"}>
              <BodyEditor body={t().draft.body} mutate={mutBody} setBody={(b) => updateDraft(key, (d) => { d.body = b; })} />
            </Show>
            <Show when={t().sub === "auth"}>
              <AuthEditor auth={t().draft.auth} mutate={mutAuth} setAuth={(a) => updateDraft(key, (d) => { d.auth = a; })} allowInherit collectionId={t().collectionId} inheritNote={inherited()} />
            </Show>
            <Show when={t().sub === "assertions"}>
              <AssertionsEditor assertions={t().draft.assertions} mutate={(fn) => updateDraft(key, (d) => fn(d.assertions))} results={t().result?.response?.assertions} />
            </Show>
            <Show when={t().sub === "scripts"}>
              <div class="col">
                <div class="callout info">Scripts are preserved so the collection can be exported unchanged. Volley never executes scripts.</div>
                <For each={t().draft.scripts}>{(s) => (<><div class="field-label">{s.listen}</div><pre class="raw selectable">{JSON.stringify(s.raw, null, 2)}</pre></>)}</For>
              </div>
            </Show>
            <Show when={t().sub === "docs"}>
              <textarea style={{ width: "100%", height: "100%", "min-height": "140px" }} placeholder="Notes about this request (stored with it)" aria-label="Description"
                value={t().draft.description} onInput={(e) => updateDraft(key, (d) => { d.description = e.currentTarget.value; })} />
            </Show>
          </div>
        </div>
        <div class="pane"><ResponsePane tabKey={key} /></div>
      </div>
      <Show when={curl()}><CurlImportDialog tabKey={key} onClose={() => setCurl(false)} /></Show>
      <Show when={saveDialogFor() === key}><SaveToCollectionDialog tabKey={key} onClose={() => setSaveDialogFor(null)} /></Show>
    </div>
  );
}
