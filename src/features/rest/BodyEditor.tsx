import { createEffect, createSignal, For, Show } from "solid-js";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../../api";
import type { Body, FileStat, FormField, KeyVal } from "../../types";
import { CodeEditor } from "../../lib/CodeEditor";
import { baseName, fmtBytes, prettyJson } from "../../lib/format";
import { fail, toast } from "../../store";
import { KeyValueTable } from "./KeyValueTable";
import type { Mut } from "./mut";

type Mode = Body["mode"];
const MODES: { id: Mode; label: string }[] = [
  { id: "none", label: "None" }, { id: "json", label: "JSON" }, { id: "raw", label: "Raw text" },
  { id: "urlEncoded", label: "x-www-form-urlencoded" }, { id: "formData", label: "multipart form-data" }, { id: "binary", label: "Binary file" },
];

export function bodyForMode(old: Body, mode: Mode): Body {
  const text = old.mode === "json" || old.mode === "raw" ? old.text : "";
  switch (mode) {
    case "none": return { mode: "none" };
    case "json": return { mode: "json", text };
    case "raw": return { mode: "raw", text, contentType: old.mode === "raw" ? old.contentType : undefined };
    case "urlEncoded":
      if (old.mode === "urlEncoded") return old;
      return { mode: "urlEncoded", fields: old.mode === "formData" ? old.fields.filter((f) => f.kind === "text").map((f): KeyVal => ({ key: f.key, value: f.value, enabled: f.enabled })) : [] };
    case "formData":
      if (old.mode === "formData") return old;
      return { mode: "formData", fields: old.mode === "urlEncoded" ? old.fields.map((f): FormField => ({ key: f.key, kind: "text", value: f.value, files: [], enabled: f.enabled })) : [] };
    case "binary": return { mode: "binary", path: null };
    case "unsupported": return old;
  }
}

function useFileStats(paths: () => string[]) {
  const [stats, setStats] = createSignal<Record<string, FileStat>>({});
  createEffect(() => {
    const ps = paths().filter((x) => x && !x.includes("{{"));
    if (!ps.length) return;
    api.fileInfo(ps).then((r) => setStats((s) => ({ ...s, ...Object.fromEntries(r.map((x) => [x.path, x])) }))).catch(() => undefined);
  });
  return stats;
}

async function pick(multiple: boolean): Promise<string[]> {
  try {
    const sel = await open({ multiple });
    if (!sel) return [];
    return Array.isArray(sel) ? sel : [sel];
  } catch (e) { fail(e); return []; }
}

function FileChip(p: { path: string; stat: FileStat | undefined; onRemove?: () => void; onReselect: () => void }) {
  const templated = () => p.path.includes("{{");
  const missing = () => !templated() && p.stat !== undefined && !p.stat.exists;
  return (
    <div class={`filechip ${missing() ? "missing" : ""}`} title={p.path}>
      <span class="ellipsis grow">{baseName(p.path)}</span>
      <Show when={p.stat?.exists}><span class="muted">{fmtBytes(p.stat!.size)}</span></Show>
      <Show when={missing()}><span>missing</span><button class="btn small" onClick={p.onReselect}>Re-select</button></Show>
      <Show when={p.onRemove}><button class="btn ghost icon" aria-label={`Remove ${baseName(p.path)}`} onClick={p.onRemove}>✕</button></Show>
    </div>
  );
}

export function BodyEditor(p: { body: Body; setBody: (b: Body) => void; mutate: Mut<Body> }) {
  const b = () => p.body;
  const urlFields = (): KeyVal[] => (p.body.mode === "urlEncoded" ? p.body.fields : []);
  const formFields = (): FormField[] => (p.body.mode === "formData" ? p.body.fields : []);
  const allFiles = () => (p.body.mode === "formData" ? p.body.fields.flatMap((f) => (f.kind === "file" ? f.files : [])) : p.body.mode === "binary" && p.body.path ? [p.body.path] : []);
  const stats = useFileStats(allFiles);
  const setField = (i: number, patch: Partial<FormField>) => p.mutate((x) => { if (x.mode === "formData" && x.fields[i]) Object.assign(x.fields[i], patch); });
  const beautify = () => {
    const bd = p.body;
    if (bd.mode !== "json") return;
    const out = prettyJson(bd.text);
    if (out === null) toast("Not valid JSON, cannot beautify", "error");
    else p.mutate((x) => { if (x.mode === "json") x.text = out; });
  };
  return (
    <div class="col" style={{ height: "100%", "min-height": "0" }}>
      <div class="row wrap">
        <label for="body-mode" class="muted">Body type</label>
        <select id="body-mode" value={b().mode} onChange={(e) => p.setBody(bodyForMode(p.body, e.currentTarget.value as Mode))}>
          <Show when={b().mode === "unsupported"}><option value="unsupported">Unsupported (kept)</option></Show>
          <For each={MODES}>{(m) => <option value={m.id}>{m.label}</option>}</For>
        </select>
        <Show when={b().mode === "json"}><button class="btn small" onClick={beautify}>Beautify</button></Show>
        <Show when={b().mode === "raw"}>
          <label for="raw-ct" class="muted">Content-Type</label>
          <input id="raw-ct" list="raw-cts" placeholder="text/plain" value={(p.body as { contentType?: string }).contentType ?? ""}
            onInput={(e) => { const v = e.currentTarget.value; p.mutate((x) => { if (x.mode === "raw") x.contentType = v || undefined; }); }} />
          <datalist id="raw-cts"><option value="text/plain" /><option value="application/xml" /><option value="text/html" /><option value="application/javascript" /></datalist>
        </Show>
      </div>
      <Show when={b().mode === "none"}><div class="muted">This request has no body.</div></Show>
      <Show when={b().mode === "json" || b().mode === "raw"}>
        <div class="grow" style={{ "min-height": "120px" }}>
          <CodeEditor language={b().mode === "json" ? "json" : "text"} value={(p.body as { text: string }).text}
            onChange={(v) => p.mutate((x) => { if (x.mode === "json" || x.mode === "raw") x.text = v; })} placeholder={b().mode === "json" ? '{ "key": "value" }' : ""} />
        </div>
      </Show>
      <Show when={b().mode === "urlEncoded"}>
        <KeyValueTable label="Form fields" rows={urlFields()} mutate={(fn) => p.mutate((x) => { if (x.mode === "urlEncoded") fn(x.fields); })} />
      </Show>
      <Show when={b().mode === "formData"}>
        <div class="grow" style={{ overflow: "auto" }}>
          <For each={formFields()}>{(f, i) => (
            <div class="kv-row fd">
              <input type="checkbox" checked={f.enabled} aria-label="Enable field" onChange={(e) => setField(i(), { enabled: e.currentTarget.checked })} />
              <input type="text" value={f.key} placeholder="Field name" aria-label="Field name" onInput={(e) => setField(i(), { key: e.currentTarget.value })} />
              <select value={f.kind} aria-label="Field type" onChange={(e) => setField(i(), { kind: e.currentTarget.value as "text" | "file" })}>
                <option value="text">Text</option><option value="file">File(s)</option>
              </select>
              <Show when={f.kind === "text"} fallback={
                <div class="col" style={{ gap: "4px" }}>
                  <For each={f.files}>{(path, fi) => (
                    <FileChip path={path} stat={stats()[path]}
                      onRemove={() => setField(i(), { files: f.files.filter((_, k) => k !== fi()) })}
                      onReselect={async () => { const [np] = await pick(false); if (np) setField(i(), { files: f.files.map((q, k) => (k === fi() ? np : q)) }); }} />
                  )}</For>
                  <div><button class="btn small" onClick={async () => { const ps = await pick(true); if (ps.length) setField(i(), { files: [...f.files, ...ps.filter((x) => !f.files.includes(x))] }); }}>
                    {f.files.length ? "Add files…" : "Choose files…"}</button></div>
                </div>
              }>
                <input type="text" value={f.value} placeholder="Value" aria-label="Value" onInput={(e) => setField(i(), { value: e.currentTarget.value })} />
              </Show>
              <button class="btn ghost icon" aria-label="Delete field" onClick={() => p.mutate((x) => { if (x.mode === "formData") x.fields.splice(i(), 1); })}>✕</button>
            </div>
          )}</For>
          <div class="row">
            <button class="btn small" onClick={() => p.mutate((x) => { if (x.mode === "formData") x.fields.push({ key: "", kind: "text", value: "", files: [], enabled: true }); })}>+ Add text field</button>
            <button class="btn small" onClick={() => p.mutate((x) => { if (x.mode === "formData") x.fields.push({ key: "file", kind: "file", value: "", files: [], enabled: true }); })}>+ Add file field</button>
          </div>
        </div>
      </Show>
      <Show when={b().mode === "binary"}>
        {(() => {
          const path = () => (p.body.mode === "binary" ? p.body.path : null);
          const choose = async () => { const [np] = await pick(false); if (np) p.mutate((x) => { if (x.mode === "binary") x.path = np; }); };
          return (
            <div class="col" style={{ "max-width": "520px" }}>
              <Show when={path()} fallback={<div class="muted">No file chosen. The file is sent as the raw request body.</div>}>
                {(pp) => <FileChip path={pp()} stat={stats()[pp()]} onReselect={choose} />}
              </Show>
              <div><button class="btn small" onClick={choose}>{path() ? "Change file…" : "Choose file…"}</button></div>
            </div>
          );
        })()}
      </Show>
      <Show when={b().mode === "unsupported"}>
        {(() => {
          const u = () => p.body as { kind: string; raw: unknown };
          return (
            <div class="col">
              <div class="callout"><b>Cannot run.</b> This body type ("{u().kind}") is not supported. It is kept as-is for re-export, and the request will not be sent.</div>
              <pre class="raw selectable">{JSON.stringify(u().raw, null, 2)}</pre>
            </div>
          );
        })()}
      </Show>
    </div>
  );
}
