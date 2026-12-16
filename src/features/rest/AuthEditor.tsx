import { createSignal, For, Show } from "solid-js";
import { api } from "../../api";
import { newBearer, newTokenEndpoint, uid } from "../../factories";
import { activeEnvId, fail, refreshShared, shared, toast } from "../../store";
import { promptDialog } from "../../ui";
import type { Auth, AuthField, LoginResult, TokenEndpoint } from "../../types";
import { prettyJson } from "../../lib/format";
import { plain } from "../sidebar/persist";
import { KeyValueTable } from "./KeyValueTable";
import type { Mut } from "./mut";

type Kind = Auth["type"];

function SecretInput(p: { value: string; onInput: (v: string) => void; label: string; placeholder?: string }) {
  const [show, setShow] = createSignal(false);
  return (
    <span class="row" style={{ gap: "4px", "min-width": "0" }}>
      <input class="grow" type={show() ? "text" : "password"} autocomplete="off" value={p.value} placeholder={p.placeholder} aria-label={p.label} onInput={(e) => p.onInput(e.currentTarget.value)} />
      <button class="btn small" type="button" aria-pressed={show()} onClick={() => setShow(!show())}>{show() ? "Hide" : "Show"}</button>
    </span>
  );
}

export function AuthEditor(p: {
  auth: Auth;
  setAuth: (a: Auth) => void;
  mutate: Mut<Auth>;
  allowInherit: boolean;
  collectionId: string | null;
  /** Text shown when the mode is "inherit". */
  inheritNote?: string;
}) {
  const kind = (): Kind => p.auth.type;
  const change = (k: Kind) => {
    switch (k) {
      case "inherit": return p.setAuth({ type: "inherit" });
      case "none": return p.setAuth({ type: "none" });
      case "bearer": return p.setAuth(newBearer());
      case "tokenEndpoint": return p.setAuth({ type: "tokenEndpoint", ...newTokenEndpoint() });
      case "unsupported": return;
    }
  };
  const bearer = <K extends "header" | "prefix">(k: K, v: string) => p.mutate((a) => { if (a.type === "bearer") a[k] = v; });
  const te = (patch: Partial<TokenEndpoint>) => p.mutate((a) => { if (a.type === "tokenEndpoint") Object.assign(a, patch); });
  const teMut = (fn: (a: TokenEndpoint) => void) => p.mutate((a) => { if (a.type === "tokenEndpoint") fn(a); });
  const setField = (i: number, patch: Partial<AuthField>) => teMut((a) => {
    const f = a.fields[i];
    if (!f) return;
    Object.assign(f, patch);
    if (f.secret && !f.secretRef) f.secretRef = uid();
  });
  const [login, setLogin] = createSignal<LoginResult | null>(null);
  const [testing, setTesting] = createSignal(false);
  const [reveal, setReveal] = createSignal(false);
  const test = async () => {
    if (p.auth.type !== "tokenEndpoint") return;
    const { type: _t, ...config } = plain(p.auth);
    setTesting(true); setLogin(null); setReveal(false);
    try { setLogin(await api.testLogin({ config: config as TokenEndpoint, collectionId: p.collectionId, envId: activeEnvId() })); }
    catch (e) { fail(e, "Test login failed: "); }
    finally { setTesting(false); }
  };
  const saveToVault = async (token: string) => {
    const name = (await promptDialog("Save the token to the vault as", "auth_token", "Save"))?.trim();
    if (!name) return;
    try {
      const cur = await api.getShared();
      const hit = cur.vault.find((v) => v.key === name);
      if (hit) { hit.value = token; hit.enabled = true; }
      else cur.vault.push({ key: name, value: token, enabled: true, secret: true, secretRef: uid() });
      await api.saveShared(cur);
      await refreshShared();
      toast(`Saved. Use it anywhere as {{vault:${name}}}`, "success");
    } catch (e) { fail(e, "Could not save to the vault: "); }
  };
  const tokenMasked = (t: string) => (t.length <= 8 ? "••••••••" : `${t.slice(0, 4)}••••••••${t.slice(-2)}`);
  return (
    <div class="col">
      <div class="row">
        <label for="auth-kind" class="muted">Auth type</label>
        <select id="auth-kind" value={kind()} onChange={(e) => change(e.currentTarget.value as Kind)}>
          <Show when={p.allowInherit}><option value="inherit">Inherit from parent</option></Show>
          <option value="none">No auth</option>
          <option value="bearer">Bearer token</option>
          <option value="tokenEndpoint">Token endpoint (login)</option>
          <Show when={kind() === "unsupported"}><option value="unsupported">Unsupported (kept)</option></Show>
        </select>
      </div>
      <Show when={kind() === "inherit"}><div class="callout info">{p.inheritNote ?? "Uses the auth of the parent folder or collection."}</div></Show>
      <Show when={kind() === "none"}><div class="muted">No authentication is added to this request.</div></Show>
      <Show when={p.auth.type === "bearer" ? p.auth : null}>{(b) => (
        <div class="col" style={{ "max-width": "620px" }}>
          <div><div class="field-label">Token</div>
            <SecretInput label="Bearer token" value={b().token.value} placeholder="token or {{variable}}"
              onInput={(v) => p.mutate((a) => { if (a.type === "bearer") { a.token.value = v; if (!a.token.secretRef) a.token.secretRef = uid(); } })} /></div>
          <div class="grid2">
            <div><div class="field-label">Header name</div><input style={{ width: "100%" }} value={b().header} placeholder="Authorization" onInput={(e) => bearer("header", e.currentTarget.value)} /></div>
            <div><div class="field-label">Prefix</div><input style={{ width: "100%" }} value={b().prefix} placeholder="Bearer " onInput={(e) => bearer("prefix", e.currentTarget.value)} /></div>
          </div>
          <div class="row">
            <Show when={shared.vault.length}>
              <select aria-label="Use a vault entry" value="" onChange={(e) => { const k = e.currentTarget.value; e.currentTarget.value = ""; if (k) p.mutate((a) => { if (a.type === "bearer") { a.token.value = `{{vault:${k}}}`; if (!a.token.secretRef) a.token.secretRef = uid(); } }); }}>
                <option value="">Use a vault entry…</option>
                <For each={shared.vault}>{(v) => <option value={v.key}>{v.key}</option>}</For>
              </select>
            </Show>
            <span class="muted">The token is stored in the OS keychain, not in the collection file. To share one token across collections and environments, put it in the Vault and enter <span class="mono">{"{{vault:name}}"}</span>.</span>
          </div>
        </div>
      )}</Show>
      <Show when={p.auth.type === "tokenEndpoint" ? p.auth : null}>{(t) => (
        <div class="col" style={{ "max-width": "760px" }}>
          <div class="muted">Volley logs in at this endpoint, extracts the token from the JSON response and sends it with every request. Expired tokens are refreshed automatically.</div>
          <div class="row">
            <select value={t().method} aria-label="Login method" onChange={(e) => te({ method: e.currentTarget.value })}>
              <option>POST</option><option>GET</option><option>PUT</option>
            </select>
            <input class="grow mono" value={t().url} placeholder="https://auth.example.com/token" aria-label="Token endpoint URL" onInput={(e) => te({ url: e.currentTarget.value })} />
          </div>
          <div class="field-label">Headers</div>
          <KeyValueTable label="Login headers" rows={t().headers} mutate={(fn) => teMut((a) => fn(a.headers))} />
          <div class="row">
            <span class="field-label" style={{ margin: 0 }}>Body encoding</span>
            <select value={t().encoding} aria-label="Body encoding" onChange={(e) => te({ encoding: e.currentTarget.value as "json" | "form" })}>
              <option value="json">JSON</option><option value="form">Form (urlencoded)</option>
            </select>
          </div>
          <div class="field-label">Fields</div>
          <For each={t().fields}>{(f, i) => (
            <div class="kv-row auth">
              <input value={f.key} placeholder="Field" aria-label="Field name" onInput={(e) => setField(i(), { key: e.currentTarget.value })} />
              <Show when={f.secret} fallback={<input value={f.value} placeholder="Value" aria-label="Field value" onInput={(e) => setField(i(), { value: e.currentTarget.value })} />}>
                <SecretInput label="Secret field value" value={f.value} onInput={(v) => setField(i(), { value: v })} />
              </Show>
              <label class="row" style={{ gap: "4px" }}><input type="checkbox" checked={f.secret} onChange={(e) => setField(i(), { secret: e.currentTarget.checked })} />secret</label>
              <button class="btn ghost icon" aria-label={`Delete field ${f.key}`} onClick={() => teMut((a) => { a.fields.splice(i(), 1); })}>✕</button>
            </div>
          )}</For>
          <div><button class="btn small" onClick={() => teMut((a) => { a.fields.push({ key: "", value: "", secret: false }); })}>+ Add field</button></div>
          <div class="grid2">
            <div><div class="field-label">Token path (JSON)</div><input class="mono" style={{ width: "100%" }} value={t().tokenPath} placeholder="$.access_token" onInput={(e) => te({ tokenPath: e.currentTarget.value })} /></div>
            <div><div class="field-label">Expiry path (optional)</div><input class="mono" style={{ width: "100%" }} value={t().expiryPath ?? ""} placeholder="$.expires_in" onInput={(e) => te({ expiryPath: e.currentTarget.value || null })} /></div>
            <div><div class="field-label">Refresh token path (optional)</div><input class="mono" style={{ width: "100%" }} value={t().refreshTokenPath ?? ""} placeholder="$.refresh_token" onInput={(e) => te({ refreshTokenPath: e.currentTarget.value || null })} /></div>
            <div><div class="field-label">Refresh field name</div><input style={{ width: "100%" }} value={t().refreshField} placeholder="refresh_token" onInput={(e) => te({ refreshField: e.currentTarget.value })} /></div>
            <div><div class="field-label">Header name</div><input style={{ width: "100%" }} value={t().header} placeholder="Authorization" onInput={(e) => te({ header: e.currentTarget.value })} /></div>
            <div><div class="field-label">Prefix</div><input style={{ width: "100%" }} value={t().prefix} placeholder="Bearer " onInput={(e) => te({ prefix: e.currentTarget.value })} /></div>
          </div>
          <div class="row">
            <button class="btn" disabled={testing() || !t().url.trim()} onClick={test}>{testing() ? "Logging in…" : "Test login"}</button>
          </div>
          <Show when={login()}>{(r) => (
            <div class="panel col" style={{ padding: "10px" }}>
              <div class="row">
                <span class={`pill ${r().ok ? "s2" : "s5"}`}>{r().ok ? "Login OK" : "Login failed"}</span>
                <Show when={r().status !== null}><span class="muted">HTTP {r().status}</span></Show>
                <Show when={r().expiresInSecs !== null}><span class="muted">expires in {r().expiresInSecs}s</span></Show>
                <Show when={r().hasRefreshToken}><span class="muted">refresh token found</span></Show>
              </div>
              <Show when={r().error}><div class="callout error">{r().error}</div></Show>
              <Show when={r().token}>{(tok) => (
                <div class="row"><span class="muted">Token</span><span class="mono selectable ellipsis">{reveal() ? tok() : tokenMasked(tok())}</span>
                  <button class="btn small" onClick={() => setReveal(!reveal())}>{reveal() ? "Hide" : "Reveal"}</button>
                  <button class="btn small" onClick={() => void saveToVault(tok())} title="Keep this token in the vault so any request can use it as {{vault:name}}">Save to vault…</button></div>
              )}</Show>
              <div class="field-label">Response body</div>
              <pre class="raw selectable">{prettyJson(r().body) ?? r().body}</pre>
            </div>
          )}</Show>
        </div>
      )}</Show>
      <Show when={p.auth.type === "unsupported" ? p.auth : null}>{(u) => (
        <div class="col">
          <div class="callout"><b>Not supported.</b> Auth type "{u().kind}" is kept for re-export only. The request will not be sent until you choose another auth type.</div>
          <pre class="raw selectable">{JSON.stringify(u().raw, null, 2)}</pre>
        </div>
      )}</Show>
    </div>
  );
}
