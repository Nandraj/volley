import { onCleanup, onMount, Show } from "solid-js";
import { api } from "../../api";
import { confirmDialog } from "../../ui";
import { fail, setView } from "../../store";
import { SetupScreen } from "./SetupScreen";
import { RunDetail } from "./RunDetail";
import { attachRunEvents, dismissRun, paused, result, retryFailed, runId, series, setOpenRunId, snap } from "./session";
import "./load.css";

export function LoadWorkspace() {
  onMount(() => onCleanup(attachRunEvents()));
  const state = () => (result()?.state ?? (paused() ? "paused" : "running"));
  const finished = () => result() !== null;
  const stop = async () => {
    if (!(await confirmDialog("Stop the run? Calls already completed are kept as partial results.", { title: "Stop run", ok: "Stop", danger: true }))) return;
    try { await api.loadStop(); } catch (e) { fail(e); }
  };
  const call = (f: () => Promise<void>) => () => { f().catch((e) => fail(e)); };
  return (
    <Show when={runId()} fallback={<SetupScreen onStarted={() => undefined} />}>
      {(id) => (
        <div class="load-root">
          <RunDetail runId={id()} snapshot={snap} series={series} state={state} reason={() => result()?.reason} seed={() => result()?.seed}
            active={() => !finished()} live={true}
            onRetry={() => { void retryFailed({ id: id() }); }}
            actions={
              <Show when={!finished()} fallback={
                <>
                  <button class="btn primary" onClick={dismissRun}>New run</button>
                  <button class="btn" disabled={snap().failed === 0} onClick={() => { void retryFailed({ id: id() }); }} title={snap().failed === 0 ? "No failed calls" : "Re-run only the failed calls"}>Retry failed only</button>
                  <button class="btn" onClick={() => { setOpenRunId(id()); setView("runs"); }}>View in Runs</button>
                </>
              }>
                <Show when={paused()} fallback={<button class="btn" onClick={call(() => api.loadPause())}>Pause</button>}>
                  <button class="btn primary" onClick={call(() => api.loadResume())}>Resume</button>
                </Show>
                <button class="btn danger" onClick={() => void stop()}>Stop</button>
              </Show>
            } />
        </div>
      )}
    </Show>
  );
}
