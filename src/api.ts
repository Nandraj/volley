// Typed wrappers for every Rust command. The web view never touches the network or the disk directly.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type * as T from "./types";

export const api = {
  appInfo: () => invoke<T.AppInfo>("app_info"),
  listCollections: () => invoke<T.Collection[]>("list_collections"),
  saveCollection: (collection: T.Collection) => invoke<void>("save_collection", { collection }),
  deleteCollection: (id: string) => invoke<void>("delete_collection", { id }),
  duplicateCollection: (id: string) => invoke<T.Collection>("duplicate_collection", { id }),
  reorderCollections: (ids: string[]) => invoke<void>("reorder_collections", { ids }),
  listEnvironments: () => invoke<T.Environment[]>("list_environments"),
  saveEnvironment: (environment: T.Environment) => invoke<void>("save_environment", { environment }),
  deleteEnvironment: (id: string) => invoke<void>("delete_environment", { id }),
  listHistory: (limit?: number) => invoke<T.HistoryEntry[]>("list_history", { limit }),
  clearHistory: () => invoke<void>("clear_history"),
  getSetting: (key: string) => invoke<string | null>("get_setting", { key }),
  setSetting: (key: string, value: string) => invoke<void>("set_setting", { key, value }),
  fileInfo: (paths: string[]) => invoke<T.FileStat[]>("file_info", { paths }),

  listSettings: (prefix: string) => invoke<Record<string, string>>("list_settings", { prefix }),
  getShared: () => invoke<T.Shared>("get_shared"),
  saveShared: (shared: T.Shared) => invoke<void>("save_shared", { shared }),
  responseList: (requestId: string, limit?: number) => invoke<T.StoredMeta[]>("response_list", { requestId, limit }),
  responseGet: (id: number) => invoke<T.SendResult | null>("response_get", { id }),
  responseDelete: (id: number) => invoke<void>("response_delete", { id }),
  responseClear: (requestId: string | null) => invoke<void>("response_clear", { requestId }),
  responseStore: (requestId: string, result: T.SendResult) => invoke<number>("response_store", { requestId, result }),
  tabsSave: (state: unknown) => invoke<void>("tabs_save", { state }),
  tabsLoad: () => invoke<{ active: string | null; tabs: unknown[] } | null>("tabs_load"),

  sendRequest: (args: { request: T.Request; collectionId?: string | null; envId?: string | null; sendId: string; timeoutMs?: number; keep?: boolean }) =>
    invoke<T.SendResult>("send_request", { args }),
  cancelSend: (sendId: string) => invoke<void>("cancel_send", { sendId }),
  saveResponse: (sendId: string, path: string) => invoke<number>("save_response", { sendId, path }),
  runAll: (args: { collectionId: string; folderId?: string | null; envId?: string | null; reportId: string }) => invoke<T.Report>("run_all", { args }),
  testLogin: (args: { config: T.TokenEndpoint; collectionId?: string | null; envId?: string | null }) => invoke<T.LoginResult>("test_login", { args }),
  curlParse: (text: string) => invoke<T.Request>("curl_parse", { text }),
  curlExport: (request: T.Request) => invoke<string>("curl_export", { request }),

  importPreview: (paths: string[]) => invoke<T.Preview>("import_preview", { paths }),
  importCommit: (previewId: string, decisions: T.Decision[]) => invoke<{ collections: number; environments: number }>("import_commit", { previewId, decisions }),
  exportCollection: (args: { collectionId: string; folderId?: string | null; includeSecrets: boolean; path: string }) => invoke<T.ExportOut>("export_collection", { args }),
  exportEnvironment: (args: { envId: string; includeSecrets: boolean; path: string }) => invoke<T.ExportOut>("export_environment", { args }),

  loadPreflight: (args: T.LoadArgs) => invoke<T.Preflight>("load_preflight", { args }),
  loadStart: (args: T.LoadArgs) => invoke<string>("load_start", { args }), // rejects with T.StartError
  loadPause: () => invoke<void>("load_pause"),
  loadResume: () => invoke<void>("load_resume"),
  loadStop: () => invoke<void>("load_stop"),
  loadState: () => invoke<T.LoadState | null>("load_state"),
  runsList: () => invoke<T.RunMeta[]>("runs_list"),
  runGet: (runId: string) => invoke<T.RunMeta | null>("run_get", { runId }),
  runRows: (runId: string, query: T.RowQuery) => invoke<{ rows: T.RunRow[]; total: number }>("run_rows", { runId, query }),
  runDelete: (runId: string) => invoke<void>("run_delete", { runId }),
  runExport: (args: { runId: string; format: "csv" | "json" | "summary"; query?: Partial<T.RowQuery> | null; path: string }) => invoke<number>("run_export", { args }),
};

export const events = {
  onLoadTick: (cb: (t: T.Tick) => void): Promise<UnlistenFn> => listen<T.Tick>("load:tick", (e) => cb(e.payload)),
  onLoadDone: (cb: (p: { runId: string; result: T.RunResult }) => void): Promise<UnlistenFn> => listen("load:done", (e) => cb(e.payload as { runId: string; result: T.RunResult })),
  onSendProgress: (cb: (p: { sendId: string; sent: number; total: number }) => void): Promise<UnlistenFn> => listen("send:progress", (e) => cb(e.payload as { sendId: string; sent: number; total: number })),
  onReportProgress: (cb: (p: { reportId: string; index: number; total: number; item: T.ReportItem }) => void): Promise<UnlistenFn> =>
    listen("report:progress", (e) => cb(e.payload as { reportId: string; index: number; total: number; item: T.ReportItem })),
};

export function errMsg(e: unknown): string {
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return JSON.stringify(e);
}
