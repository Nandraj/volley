import { createEffect, createMemo, createSignal, For, Index, onMount, Show } from "solid-js";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../../api";
import { METHODS, kv, newBearer, newRequest } from "../../factories";
import { activeEnvId, allRequests, collections, loadTarget, setLoadTarget } from "../../store";
import { buildConfig, DEFAULT_FORM, type SetupForm } from "../../lib/loadConfig";
import { parsePosInt } from "../../lib/loadHelpers";
import type { Auth, Body, FormField, KeyVal, LoadArgs, Request } from "../../types";
import { PreRunModal } from "./PreRunModal";
import "./load.css";

interface Target { collectionId: string | null; request: Request; origin: "saved" | "new" | "rest" }
const [target, setTarget] = createSignal<Target | null>(null);
const [form, setForm] = createSignal<SetupForm>({ ...DEFAULT_FORM });
const [snippetCap, setSnippetCap] = createSignal("4096");
const deepCopy = <T,>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
const upd = (f: (r: Request) => Request) => setTarget((t) => (t ? { ...t, request: f(t.request) } : t));

export function authSummary(a: Auth, collectionId: string | null): string {
  switch (a.type) {
    case "none": return "No authentication";
    case "bearer": return `Bearer token (header ${a.header})`;
    case "tokenEndpoint": return `Token endpoint ${a.method} ${a.url || "(no URL)"}: the app logs in once before the run and shares the token`;
    case "unsupported": return `Unsupported auth (${a.kind})`;
    case "inherit": {
      const c = collections.find((x) => x.id === collectionId);
      return c ? `Inherited from collection "${c.name}" (${c.auth.type === "tokenEndpoint" ? "token endpoint: logs in once before the run" : c.auth.type})` : "Inherited (no collection: none)";
    }
  }
}

function Field(p: { label: string; error?: string; help?: string; children: import("solid-js").JSX.Element }) {
  return <div class="field"><label>{p.label}</label>{p.children}<Show when={p.error}><span class="errtext" role="alert">{p.error}</span></Show><Show when={!p.error && p.help}><span class="help">{p.help}</span></Show></div>;
}

function KvEditor(p: { rows: KeyVal[]; onChange: (r: KeyVal[]) => void; label: string }) {
  const set = (i: number, patch: Partial<KeyVal>) => p.onChange(p.rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));
  return (
    <div>
      <Index each={p.rows}>{(r, i) => (
        <div class="kv-row">
          <input type="checkbox" checked={r().enabled} aria-label={`${p.label} ${i + 1} enabled`} onChange={(e) => set(i, { enabled: e.currentTarget.checked })} />
          <input placeholder="Key" aria-label={`${p.label} key`} value={r().key} onInput={(e) => set(i, { key: e.currentTarget.value })} />
          <input placeholder="Value" aria-label={`${p.label} value`} value={r().value} onInput={(e) => set(i, { value: e.currentTarget.value })} />
          <button class="btn ghost icon" aria-label="Remove" onClick={() => p.onChange(p.rows.filter((_, j) => j !== i))}>✕</button>
        </div>
      )}</Index>
      <button class="btn small" onClick={() => p.onChange([...p.rows, kv()])}>+ Add</button>
    </div>
  );
}

type BodyKind = "none" | "json" | "raw" | "formData" | "binary" | "other";
const bodyKind = (b: Body): BodyKind => (b.mode === "none" || b.mode === "json" || b.mode === "raw" || b.mode === "formData" || b.mode === "binary" ? b.mode : "other");

function RequestEditor(p: { r: Request }) {
  const body = () => p.r.body;
  const setKind = (k: BodyKind) => {
    const b: Body = k === "json" ? { mode: "json", text: "" } : k === "raw" ? { mode: "raw", text: "" } : k === "formData" ? { mode: "formData", fields: [] } : k === "binary" ? { mode: "binary", path: null } : { mode: "none" };
    upd((r) => ({ ...r, body: b }));
  };
  const formRows = (): KeyVal[] => { const b = body(); return b.mode === "formData" ? b.fields.filter((f) => f.kind === "text").map((f) => ({ key: f.key, value: f.value, enabled: f.enabled })) : []; };
  const setForm = (rows: KeyVal[]) => {
    const b = body();
    if (b.mode !== "formData") return;
    const files = b.fields.filter((f) => f.kind === "file");
    const texts: FormField[] = rows.map((r) => ({ key: r.key, kind: "text", value: r.value, files: [], enabled: r.enabled }));
    upd((x) => ({ ...x, body: { mode: "formData", fields: [...texts, ...files] } }));
  };
  const authKind = () => (p.r.auth.type === "none" || p.r.auth.type === "bearer" ? p.r.auth.type : p.r.auth.type === "inherit" ? "inherit" : "keep");
  return (
    <div class="col panel" style={{ padding: "10px" }}>
      <div class="row">
        <select aria-label="Method" value={p.r.method} onChange={(e) => upd((r) => ({ ...r, method: e.currentTarget.value }))}>
          <For each={METHODS}>{(m) => <option value={m}>{m}</option>}</For>
        </select>
        <input class="grow mono" aria-label="Request URL" placeholder="https://api.example.com/path or {{baseUrl}}/path" value={p.r.url} onInput={(e) => upd((r) => ({ ...r, url: e.currentTarget.value }))} />
      </div>
      <div class="muted">Headers</div>
      <KvEditor label="Header" rows={p.r.headers} onChange={(h) => upd((r) => ({ ...r, headers: h }))} />
      <div class="row">
        <span class="muted">Body</span>
        <select aria-label="Body mode" value={bodyKind(body())} onChange={(e) => setKind(e.currentTarget.value as BodyKind)}>
          <option value="none">None</option><option value="json">JSON</option><option value="raw">Raw text</option>
          <option value="formData">Form-data</option><option value="binary">Binary file</option>
          <Show when={bodyKind(body()) === "other"}><option value="other">(kept as in the saved request)</option></Show>
        </select>
        <span class="muted">Auth</span>
        <select aria-label="Auth" value={authKind()} onChange={(e) => { const v = e.currentTarget.value; if (v === "none") upd((r) => ({ ...r, auth: { type: "none" } })); else if (v === "bearer") upd((r) => ({ ...r, auth: newBearer() })); else if (v === "inherit") upd((r) => ({ ...r, auth: { type: "inherit" } })); }}>
          <option value="inherit">Inherit</option><option value="none">None</option><option value="bearer">Bearer token</option>
          <Show when={authKind() === "keep"}><option value="keep">(kept as saved)</option></Show>
        </select>
        <Show when={p.r.auth.type === "bearer"}>
          <input type="password" aria-label="Bearer token" placeholder="token" value={p.r.auth.type === "bearer" ? p.r.auth.token.value : ""}
            onInput={(e) => { const v = e.currentTarget.value; upd((r) => (r.auth.type === "bearer" ? { ...r, auth: { ...r.auth, token: { ...r.auth.token, value: v } } } : r)); }} />
        </Show>
      </div>
      <Show when={body().mode === "json" || body().mode === "raw"}>
        <textarea class="mono" rows={6} aria-label="Body text" value={(body() as { text: string }).text}
          onInput={(e) => { const t = e.currentTarget.value; upd((r) => ({ ...r, body: r.body.mode === "json" ? { mode: "json", text: t } : r.body.mode === "raw" ? { ...r.body, text: t } : r.body })); }} />
      </Show>
      <Show when={body().mode === "formData"}>
        <div class="muted">Text fields (the file field is added per call from the folder below)</div>
        <KvEditor label="Form field" rows={formRows()} onChange={setForm} />
      </Show>
      <Show when={body().mode === "binary"}>
        <input class="mono" aria-label="Binary file path" placeholder="File path (not needed for file-based runs)" value={(body() as { path: string | null }).path ?? ""}
          onInput={(e) => { const v = e.currentTarget.value; upd((r) => ({ ...r, body: { mode: "binary", path: v || null } })); }} />
      </Show>
    </div>
  );
}

export function SetupScreen(p: { onStarted: () => void }) {
  const [search, setSearch] = createSignal("");
  const [editing, setEditing] = createSignal(false);
  const [showModal, setShowModal] = createSignal(false);
  onMount(() => { void api.getSetting("responseStoreCap").then((v) => { if (v && parsePosInt(v)) setSnippetCap(v); }); });
  // consume a hand-off from "Load test this request"
  createEffect(() => {
    const t = loadTarget();
    if (!t) return;
    setTarget({ collectionId: t.collectionId, request: deepCopy(t.request), origin: "rest" });
    setEditing(false);
    setLoadTarget(null);
  });

  const list = createMemo(() => {
    const q = search().trim().toLowerCase();
    const all = allRequests().filter((x) => !q || `${x.collectionName} ${x.path} ${x.request.url} ${x.request.method}`.toLowerCase().includes(q));
    return { items: all.slice(0, 200), more: Math.max(0, all.length - 200) };
  });
  const groups = createMemo(() => {
    const m = new Map<string, { name: string; items: ReturnType<typeof allRequests> }>();
    for (const it of list().items) { const g = m.get(it.collectionId) ?? { name: it.collectionName, items: [] }; g.items.push(it); m.set(it.collectionId, g); }
    return [...m.values()];
  });

  const built = createMemo(() => buildConfig(form()));
  const capNum = () => parsePosInt(snippetCap());
  const urlOk = () => !!target()?.request.url.trim();
  const canStart = () => !!target() && urlOk() && !!built().config && capNum() != null;
  const setF = <K extends keyof SetupForm>(k: K, v: SetupForm[K]) => setForm((f) => ({ ...f, [k]: v }));
  const args = (): LoadArgs => {
    const t = target()!;
    return { request: deepCopy(t.request), collectionId: t.collectionId, envId: activeEnvId(), config: deepCopy(built().config!), name: null };
  };
  const bodyOkForFiles = () => { const m = target()?.request.body.mode; return m === "formData" || m === "binary"; };
  const browse = async () => {
    const d = await open({ directory: true, multiple: false });
    if (typeof d === "string") setF("dir", d);
  };
  const err = (k: keyof SetupForm) => built().errors[k];
  const num = (k: "total" | "concurrency" | "timeoutMs" | "rampUpSecs" | "delayMs" | "maxRps" | "stopErrorPct" | "minCalls" | "perCall" | "seed", label: string, o: { placeholder?: string; help?: string } = {}) => (
    <Field label={label} error={err(k)} help={o.help}>
      <input inputmode="decimal" aria-label={label} aria-invalid={!!err(k)} placeholder={o.placeholder} value={form()[k]} onInput={(e) => setF(k, e.currentTarget.value)} />
    </Field>
  );

  return (
    <div class="load-root">
      <div class="panel col" style={{ padding: "12px" }}>
        <div class="row"><h3>1. Target</h3><div class="grow" />
          <button class="btn small" onClick={() => { setTarget({ collectionId: null, request: newRequest("Load test request"), origin: "new" }); setEditing(true); }}>New request</button>
        </div>
        <Show when={target()}>{(t) => (
          <div class="callout info col" style={{ gap: "4px" }}>
            <div class="row wrap">
              <span class={`method ${t().request.method}`}>{t().request.method}</span><span class="mono grow">{t().request.url || "(no URL yet)"}</span>
              <button class="btn small" onClick={() => setEditing(!editing())}>{editing() ? "Hide editor" : "Edit a copy"}</button>
            </div>
            <div class="muted">
              {t().origin === "rest" ? "Sent from the Requests view" : t().origin === "saved" ? "Saved request" : "New request"}
              {t().collectionId ? ` · collection "${collections.find((c) => c.id === t().collectionId)?.name ?? "?"}"` : " · no collection"}
              {" · "}{t().request.name}. Edits only change this copy.
            </div>
            <div>Auth: {authSummary(t().request.auth, t().collectionId)}</div>
          </div>
        )}</Show>
        <Show when={target() && editing()}><RequestEditor r={target()!.request} /></Show>
        <Show when={!target() || !editing()}>
          <div class="row"><input class="grow" aria-label="Search saved requests" placeholder="Search saved requests by name, URL, collection…" value={search()} onInput={(e) => setSearch(e.currentTarget.value)} /></div>
          <div class="picker-list" role="listbox" aria-label="Saved requests">
            <Show when={groups().length} fallback={<div class="muted" style={{ padding: "10px" }}>{allRequests().length ? "No requests match." : "No saved requests yet. Create one in Requests, or use New request."}</div>}>
              <For each={groups()}>{(g) => (
                <>
                  <div class="muted" style={{ padding: "3px 8px", "font-size": "11px", "text-transform": "uppercase" }}>{g.name}</div>
                  <For each={g.items}>{(it) => (
                    <div class={`picker-item ${target()?.request.id === it.request.id ? "sel" : ""}`} role="option" aria-selected={target()?.request.id === it.request.id} tabindex={0}
                      onClick={() => { setTarget({ collectionId: it.collectionId, request: deepCopy(it.request), origin: "saved" }); }}
                      onKeyDown={(e) => { if (e.key === "Enter") setTarget({ collectionId: it.collectionId, request: deepCopy(it.request), origin: "saved" }); }}>
                      <span class={`method ${it.request.method}`}>{it.request.method}</span><span>{it.path}</span><span class="muted mono grow" style={{ overflow: "hidden", "text-overflow": "ellipsis", "white-space": "nowrap" }}>{it.request.url}</span>
                    </div>
                  )}</For>
                </>
              )}</For>
              <Show when={list().more > 0}><div class="muted" style={{ padding: "6px 8px" }}>…and {list().more} more. Refine the search.</div></Show>
            </Show>
          </div>
        </Show>
      </div>

      <div class="panel col" style={{ padding: "12px" }}>
        <h3>2. Load</h3>
        <div class="form-grid">
          {num("total", "Total calls (N)")}
          {num("concurrency", "Concurrent calls (C)", { help: "1 ≤ C ≤ N" })}
          {num("timeoutMs", "Timeout (ms)", { placeholder: "default", help: "Optional" })}
          {num("rampUpSecs", "Ramp-up (seconds)", { placeholder: "0", help: "Spread worker start-up over this time" })}
          {num("delayMs", "Delay between calls (ms)", { placeholder: "0" })}
          {num("maxRps", "Max requests / second", { placeholder: "unlimited" })}
          {num("stopErrorPct", "Stop if error rate exceeds (%)", { placeholder: "off" })}
          {num("minCalls", "Min calls before evaluating", { help: "Used with the error-rate stop" })}
          <Field label="Response snippet bytes" error={capNum() == null ? "Whole number of at least 1." : undefined} help="Stored per call (truncated)">
            <input inputmode="numeric" aria-label="Response snippet bytes" value={snippetCap()} onInput={(e) => setSnippetCap(e.currentTarget.value)} />
          </Field>
        </div>
      </div>

      <div class="panel col" style={{ padding: "12px" }}>
        <label class="row"><input type="checkbox" checked={form().useFiles} onChange={(e) => setF("useFiles", e.currentTarget.checked)} aria-label="File-based run" /><h3>3. File-based run (upload a different file per call)</h3></label>
        <Show when={form().useFiles}>
          <Show when={target() && !bodyOkForFiles()}>
            <div class="callout">File-based runs need a request with a <strong>form-data</strong> or <strong>binary</strong> body. Edit a copy of the request and change the body mode.</div>
          </Show>
          <div class="row">
            <input class="grow mono" aria-label="Folder path" placeholder="Folder containing the files" value={form().dir} onInput={(e) => setF("dir", e.currentTarget.value)} aria-invalid={!!err("dir")} />
            <button class="btn" onClick={() => void browse()}>Browse…</button>
          </div>
          <Show when={err("dir")}><span class="errtext err">{err("dir")}</span></Show>
          <div class="form-grid">
            <label class="row"><input type="checkbox" checked={form().recursive} onChange={(e) => setF("recursive", e.currentTarget.checked)} />Include subfolders</label>
            <Field label="Extensions (comma list)"><input aria-label="Extensions" placeholder="jpg,png (blank = all)" value={form().extensions} onInput={(e) => setF("extensions", e.currentTarget.value)} /></Field>
            {num("perCall", "Files per call")}
            <Field label="Multipart field name" error={err("fieldName")}><input aria-label="Multipart field name" value={form().fieldName} onInput={(e) => setF("fieldName", e.currentTarget.value)} /></Field>
            {num("seed", "Seed (optional)", { placeholder: "random", help: "Blank = random; the seed used is shown in results" })}
            <label class="row"><input type="checkbox" checked={form().repeat} onChange={(e) => setF("repeat", e.currentTarget.checked)} />Reuse files if there are too few</label>
          </div>
        </Show>
      </div>

      <div class="row">
        <button class="btn primary" disabled={!canStart()} onClick={() => setShowModal(true)}>Start…</button>
        <Show when={!target()}><span class="muted">Choose a target first.</span></Show>
        <Show when={target() && !urlOk()}><span class="err">The request needs a URL.</span></Show>
        <Show when={built().errors.concurrency}><span class="err">{built().errors.concurrency}</span></Show>
      </div>
      <Show when={showModal() && canStart()}>
        <PreRunModal getArgs={args} onClose={() => setShowModal(false)}
          onDecision={(d) => { if ("repeat" in d) setF("repeat", true); else setForm((f) => ({ ...f, total: String(d.total), concurrency: String(Math.min(parsePosInt(f.concurrency) ?? d.total, d.total)) })); }}
          beforeStart={() => api.setSetting("responseStoreCap", String(capNum() ?? 4096))}
          onStarted={() => { setShowModal(false); p.onStarted(); }} />
      </Show>
    </div>
  );
}
