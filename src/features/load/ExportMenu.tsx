import { createSignal, Show } from "solid-js";
import { save } from "@tauri-apps/plugin-dialog";
import { api } from "../../api";
import { fail, toast } from "../../store";
import { fmtNum } from "../../lib/format";
import type { RowQuery } from "../../types";

type Fmt = "csv" | "json" | "summary";
const EXT: Record<Fmt, string> = { csv: "csv", json: "json", summary: "csv" };

export function ExportMenu(p: { runId: string; query: () => Partial<RowQuery>; filtered: () => boolean }) {
  const [scope, setScope] = createSignal<"all" | "filter">("all");
  const [busy, setBusy] = createSignal(false);
  const run = async (fmt: Fmt) => {
    const tag = fmt === "summary" ? "summary" : "rows";
    try {
      const path = await save({ defaultPath: `volley-run-${p.runId.slice(0, 8)}-${tag}.${EXT[fmt]}`, filters: [{ name: fmt === "json" ? "JSON" : "CSV", extensions: [EXT[fmt]] }] });
      if (!path) return;
      setBusy(true);
      const useQuery = fmt !== "summary" && scope() === "filter";
      const n = await api.runExport({ runId: p.runId, format: fmt, query: useQuery ? p.query() : null, path });
      toast(fmt === "summary" ? "Summary exported." : `Exported ${fmtNum(n)} row${n === 1 ? "" : "s"}.`, "success");
    } catch (e) { fail(e, "Export failed: "); } finally { setBusy(false); }
  };
  return (
    <div class="row wrap">
      <span class="muted">Export</span>
      <select aria-label="Export scope" value={scope()} onChange={(e) => setScope(e.currentTarget.value as "all" | "filter")}>
        <option value="all">All rows</option>
        <option value="filter">Current filter / search</option>
      </select>
      <Show when={scope() === "filter" && !p.filtered()}><span class="muted" style={{ "font-size": "11px" }}>(no filter active)</span></Show>
      <button class="btn small" disabled={busy()} onClick={() => void run("csv")}>Export CSV</button>
      <button class="btn small" disabled={busy()} onClick={() => void run("json")} title="Includes run settings and summary">Export JSON</button>
      <button class="btn small" disabled={busy()} onClick={() => void run("summary")}>Summary CSV</button>
    </div>
  );
}
