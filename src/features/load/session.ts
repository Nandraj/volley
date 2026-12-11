// Module-level state of the active/last load run so the dashboard survives view switches.
import { batch, createSignal } from "solid-js";
import { api, events, errMsg } from "../../api";
import { activeEnvId, setView, toast } from "../../store";
import type { LoadArgs, LogLine, RunMeta, RunResult, SeriesPoint, Snapshot, StartError } from "../../types";
import { appendCapped, emptySnapshot } from "../../lib/loadHelpers";

export const LOG_CAP = 5000;
/** Hand-off: run to open when the Runs view mounts. */
export const [openRunId, setOpenRunId] = createSignal<string | null>(null);

export const [runId, setRunId] = createSignal<string | null>(null);
export const [snap, setSnap] = createSignal<Snapshot>(emptySnapshot());
export const [series, setSeries] = createSignal<SeriesPoint[]>([]);
export const [paused, setPaused] = createSignal(false);
export const [result, setResult] = createSignal<RunResult | null>(null);
export const [logLines, setLogLines] = createSignal<LogLine[]>([]);
export const [dropped, setDropped] = createSignal(0);

let lastArgs: { runId: string; args: LoadArgs } | null = null;
let dismissedId: string | null = null;

export function adoptRun(id: string, args?: LoadArgs) {
  batch(() => {
    setRunId(id); setSnap(emptySnapshot(args?.config.total ?? 0)); setSeries([]); setPaused(false);
    setResult(null); setLogLines([]); setDropped(0);
  });
  if (args) lastArgs = { runId: id, args };
  dismissedId = null;
}
export function dismissRun() {
  dismissedId = runId();
  batch(() => { setRunId(null); setResult(null); setLogLines([]); setSeries([]); setDropped(0); setPaused(false); });
}
export const isActive = () => runId() !== null && result() === null;

function deepCopy<T>(v: T): T { return JSON.parse(JSON.stringify(v)) as T; }

/** Start a run; rejects with StartError (message + optional login details). */
export async function startRun(args: LoadArgs): Promise<string> {
  const a: LoadArgs = { ...args, request: deepCopy(args.request), config: deepCopy(args.config), envId: args.envId ?? activeEnvId() };
  const id = await api.loadStart(a);
  adoptRun(id, a);
  return id;
}

export function asStartError(e: unknown): StartError {
  if (e && typeof e === "object" && "message" in e) return e as StartError;
  return { message: errMsg(e) };
}

/** Re-run only the failed calls of a finished run. */
export async function retryFailed(meta: { id: string; settings?: RunMeta["settings"] }): Promise<boolean> {
  try {
    let args: LoadArgs;
    if (lastArgs && lastArgs.runId === meta.id) {
      args = { ...deepCopy(lastArgs.args), replayRunId: meta.id };
    } else {
      const m = meta.settings ? meta : await api.runGet(meta.id);
      const st = m?.settings;
      if (!st) { toast("Run settings not found.", "error"); return false; }
      const extra = st as Record<string, unknown>;
      args = {
        request: deepCopy(st.request), config: deepCopy(st.config), replayRunId: meta.id,
        collectionId: typeof extra.collectionId === "string" ? extra.collectionId : null,
        envId: typeof extra.envId === "string" ? extra.envId : activeEnvId(),
        name: null,
      };
    }
    await startRun(args);
    setView("load");
    return true;
  } catch (e) {
    toast(asStartError(e).message, "error");
    return false;
  }
}

/** Subscribe to tick/done events and resume an active run. Returns the cleanup function. */
export function attachRunEvents(): () => void {
  let disposed = false;
  const unlisten: (() => void)[] = [];
  const accept = (id: string): boolean => {
    const cur = runId();
    if (cur === id) return true;
    if (cur === null || result() !== null) {
      if (id === dismissedId) return false;
      adoptRun(id);
      return true;
    }
    return false;
  };
  void events.onLoadTick((t) => {
    if (!accept(t.runId)) return;
    batch(() => {
      setSnap(t.snapshot);
      if (t.snapshot.series.length) setSeries(t.snapshot.series);
      setPaused(t.paused);
      if (t.lines.length) setLogLines((p) => appendCapped(p, t.lines, LOG_CAP));
      if (t.droppedLines) setDropped((d) => d + t.droppedLines);
    });
  }).then((u) => (disposed ? u() : unlisten.push(u)));
  void events.onLoadDone((d) => {
    if (!accept(d.runId)) return;
    batch(() => {
      setResult(d.result); setSnap(d.result.summary); setPaused(false);
      if (d.result.summary.series.length) setSeries(d.result.summary.series);
    });
  }).then((u) => (disposed ? u() : unlisten.push(u)));
  void (async () => {
    try {
      const st = await api.loadState();
      if (!st || runId() !== null || st.runId === dismissedId) return;
      adoptRun(st.runId);
      batch(() => { setSnap(st.snapshot); setPaused(st.paused); if (st.snapshot.series.length) setSeries(st.snapshot.series); });
      if (st.finished) {
        const m = await api.runGet(st.runId);
        if (m?.summary) setResult(m.summary);
        else setResult({ state: "completed", reason: null, seed: null, summary: st.snapshot });
      }
    } catch (e) { toast(errMsg(e), "error"); }
  })();
  return () => { disposed = true; unlisten.splice(0).forEach((u) => u()); };
}
