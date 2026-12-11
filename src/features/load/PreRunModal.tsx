import { createSignal, For, onMount, Show } from "solid-js";
import { api, errMsg } from "../../api";
import { Modal } from "../../ui";
import { fmtBytes, fmtNum } from "../../lib/format";
import type { LoadArgs, Preflight, StartError } from "../../types";
import { asStartError, startRun } from "./session";
import { HeadersTable } from "./LogPanel";
import "./load.css";

export function PreRunModal(p: {
  getArgs: () => LoadArgs;
  /** Apply a user decision about a file shortage. */
  onDecision: (d: { repeat: true } | { total: number }) => void;
  beforeStart: () => Promise<void>;
  onClose: () => void;
  onStarted: () => void;
}) {
  const [pf, setPf] = createSignal<Preflight | null>(null);
  const [loading, setLoading] = createSignal(true);
  const [loadErr, setLoadErr] = createSignal<string | null>(null);
  const [resolved, setResolved] = createSignal<"repeat" | "reduce" | null>(null);
  const [ack, setAck] = createSignal(false);
  const [starting, setStarting] = createSignal(false);
  const [startErr, setStartErr] = createSignal<StartError | null>(null);

  const check = async () => {
    setLoading(true); setLoadErr(null);
    try { setPf(await api.loadPreflight(p.getArgs())); } catch (e) { setLoadErr(errMsg(e)); } finally { setLoading(false); }
  };
  onMount(() => void check());

  const blocked = () => !!(pf()?.targetError || pf()?.scanError);
  const needsChoice = () => !!pf()?.shortage && resolved() === null;
  const canStart = () => !!pf() && !loading() && !blocked() && !needsChoice() && ack() && !starting();

  const confirm = async () => {
    setStarting(true); setStartErr(null);
    try {
      await p.beforeStart();
      await startRun(p.getArgs());
      p.onStarted();
    } catch (e) { setStartErr(asStartError(e)); } finally { setStarting(false); }
  };

  return (
    <Modal title="Pre-run summary" width={680} onClose={p.onClose} closeOnBackdrop={false}
      footer={<>
        <button class="btn" onClick={p.onClose}>Cancel</button>
        <button class="btn primary" disabled={!canStart()} onClick={() => void confirm()}>{starting() ? "Starting…" : "Confirm & start"}</button>
      </>}>
      <div class="col">
        <Show when={loading()}><div class="muted">Checking the target and files…</div></Show>
        <Show when={loadErr()}><div class="callout error">{loadErr()}</div></Show>
        <Show when={pf()}>{(f) => (
          <>
            <Show when={f().targetError}><div class="callout error"><strong>Cannot start:</strong> {f().targetError}</div></Show>
            <Show when={f().scanError}><div class="callout error"><strong>File folder problem:</strong> {f().scanError}</div></Show>
            <table class="kvtable selectable"><tbody>
              <tr><td>Target</td><td class="mono"><span class={`method ${f().method}`}>{f().method}</span> {f().url}</td></tr>
              <tr><td>Total calls (N)</td><td>{fmtNum(p.getArgs().config.total)}</td></tr>
              <tr><td>Concurrent calls (C)</td><td>{fmtNum(p.getArgs().config.concurrency)}</td></tr>
              <tr><td>Auth</td><td>{f().auth || "none"}</td></tr>
              <Show when={p.getArgs().config.files}>{(fs) => (
                <tr><td>Files</td><td>
                  <Show when={f().scanFound != null} fallback={<span class="muted">not scanned</span>}>
                    Found {fmtNum(f().scanFound ?? 0)} files ({fmtBytes(f().scanBytes ?? 0)} total) in <span class="mono">{fs().dir}</span>
                  </Show>
                  <div class="muted">{fs().perCall} per call{fs().recursive ? ", including subfolders" : ""}{fs().extensions.length ? `, only ${fs().extensions.join(", ")}` : ""}; field "{fs().fieldName}"{resolved() === "repeat" ? "; files will be reused" : ""}</div>
                </td></tr>
              )}</Show>
              <tr><td>System limits</td><td class="muted">{f().limits.cpus} CPUs; open files soft {f().limits.openFilesSoft ?? "n/a"}, hard {f().limits.openFilesHard ?? "n/a"}</td></tr>
            </tbody></table>
            <Show when={f().missingVars.length}>
              <div class="callout"><strong>Unresolved variables:</strong> <span class="mono">{f().missingVars.map((v) => `{{${v}}}`).join(", ")}</span> will be sent as-is.</div>
            </Show>
            <For each={f().warnings}>{(w) => <div class="callout">{w}</div>}</For>
            <Show when={f().shortage}>{(s) => (
              <div class="callout error col">
                <strong>Found {fmtNum(s().found)} files but this run needs {fmtNum(s().needed)}. What should I do?</strong>
                <Show when={resolved() === null} fallback={<div class="ok">{resolved() === "repeat" ? "Files will be repeated, reshuffled after each full pass." : "Total calls reduced."}</div>}>
                  <div class="row wrap">
                    <button class="btn" onClick={() => { setResolved("repeat"); p.onDecision({ repeat: true }); }}>Repeat files (reshuffle after each full pass)</button>
                    <button class="btn" disabled={s().maxCalls < 1} onClick={() => { setResolved("reduce"); p.onDecision({ total: s().maxCalls }); void check().then(() => setResolved("reduce")); }}>Reduce total calls to floor(F / files per call)</button>
                    <button class="btn" onClick={p.onClose}>Cancel</button>
                  </div>
                  <Show when={s().maxCalls < 1}><span class="muted">Reducing is not possible: there are fewer files than one call needs.</span></Show>
                </Show>
              </div>
            )}</Show>
          </>
        )}</Show>
        <Show when={startErr()}>{(e) => (
          <div class="callout error col">
            <strong>{e().message}</strong>
            <Show when={e().login}>{(l) => (
              <>
                <div>Login status: <span class="mono">{l().status ?? "no response"}</span>{l().error ? ` (${l().error})` : ""}</div>
                <Show when={l().headers.length}><HeadersTable headers={l().headers} /></Show>
                <pre class="snip mono">{l().body || "(empty response body)"}</pre>
              </>
            )}</Show>
          </div>
        )}</Show>
        <div class="callout info"><strong>Only test systems you are authorised to test.</strong></div>
        <label class="row"><input type="checkbox" checked={ack()} onChange={(e) => setAck(e.currentTarget.checked)} aria-label="I am authorised to test this target" />I am authorised to test this target</label>
      </div>
    </Modal>
  );
}
