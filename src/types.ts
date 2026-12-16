// Mirrors crates/core/src/model.rs (camelCase JSON). Keep in sync with the Rust model.
export type Extra = Record<string, unknown>;

export interface Secret { value: string; secretRef?: string }
export interface KeyVal { key: string; value: string; enabled: boolean; description?: string; extra?: Extra }
export interface FormField {
  key: string; kind: "text" | "file"; value: string; files: string[];
  contentType?: string; enabled: boolean; description?: string; extra?: Extra;
}
export type Body =
  | { mode: "none" }
  | { mode: "json"; text: string }
  | { mode: "raw"; text: string; contentType?: string }
  | { mode: "urlEncoded"; fields: KeyVal[] }
  | { mode: "formData"; fields: FormField[] }
  | { mode: "binary"; path: string | null }
  | { mode: "unsupported"; kind: string; raw: unknown };

export interface AuthField { key: string; value: string; secret: boolean; secretRef?: string }
export interface TokenEndpoint {
  url: string; method: string; headers: KeyVal[]; encoding: "json" | "form"; fields: AuthField[];
  tokenPath: string; expiryPath?: string | null; refreshTokenPath?: string | null; refreshField: string;
  header: string; prefix: string;
}
export type Auth =
  | { type: "inherit" }
  | { type: "none" }
  | { type: "bearer"; token: Secret; header: string; prefix: string }
  | ({ type: "tokenEndpoint" } & TokenEndpoint)
  | { type: "unsupported"; kind: string; raw: unknown };

export type AssertionKind =
  | { kind: "statusEquals"; value: number }
  | { kind: "responseTimeUnder"; ms: number }
  | { kind: "headerPresent"; name: string }
  | { kind: "jsonPathEquals"; path: string; value: string }
  | { kind: "jsonPathContains"; path: string; value: string }
  | { kind: "jsonPathExists"; path: string };
export type Assertion = { id: string; enabled: boolean } & AssertionKind;

export interface ScriptEvent { listen: string; raw: unknown }
export interface Variable { key: string; value: string; enabled: boolean; secret: boolean; secretRef?: string; extra?: Extra }

export interface Request {
  id: string; name: string; description: string; method: string; url: string;
  query: KeyVal[]; pathVars: KeyVal[]; headers: KeyVal[]; body: Body; auth: Auth;
  assertions: Assertion[]; scripts: ScriptEvent[]; cannotRun?: string[]; preserved?: Extra;
}
export interface Folder {
  type: "folder"; id: string; name: string; description: string; auth: Auth; variables: Variable[];
  children: Node[]; scripts: ScriptEvent[]; preserved?: Extra;
}
export type RequestNode = { type: "request" } & Request;
export type Node = Folder | RequestNode;
export interface Collection {
  id: string; name: string; description: string; variables: Variable[]; auth: Auth;
  children: Node[]; scripts: ScriptEvent[]; preserved?: Extra;
}
export interface Environment { id: string; name: string; variables: Variable[]; preserved?: Extra }

// ---- command results ----
export interface Warning { path: string; kind: string; message: string }
export interface AssertionResult { id: string; label: string; passed: boolean; message: string }
export interface RequestInfo { method: string; url: string; headers: [string, string][]; body: string }
export interface ResponseView {
  status: number; statusText: string; headers: [string, string][]; body: string; bodyTruncated: boolean;
  isBinary: boolean; size: number; durationMs: number; assertions: AssertionResult[];
}
export interface SendResult {
  response: ResponseView | null; error: string | null; errorKind: string | null;
  request: RequestInfo | null; missingVars: string[]; auth: string;
  /** Row id in the stored response history, when this response was kept. */
  storedId?: number | null;
}
export interface StoredMeta { id: number; ts: number; method: string | null; url: string | null; status: number | null; durationMs: number | null; size: number | null }
export interface Shared { globals: Variable[]; vault: Variable[] }
export interface LoginResult {
  ok: boolean; status: number | null; body: string; headers: [string, string][]; token: string | null;
  expiresInSecs: number | null; hasRefreshToken: boolean; error: string | null;
}
export interface ReportItem {
  requestId: string; name: string; path: string; method: string; url: string;
  outcome: "passed" | "failed" | "no-assertions" | "error" | "cannot-run";
  status: number | null; durationMs: number | null; error: string | null; assertions: AssertionResult[];
}
export interface Report {
  items: ReportItem[]; passed: number; failed: number; errors: number; noAssertions: number;
  cannotRun: number; cancelled: boolean; durationMs: number;
}
export interface PreviewItem {
  kind: "collection" | "environment" | "error"; fileName: string; name: string; folders: number;
  requests: number; variables: number; warnings: Warning[]; error: string | null; conflictId: string | null;
}
export interface Preview { previewId: string; items: PreviewItem[] }
export interface Decision { index: number; action: "replace" | "keepBoth" | "skip" }
export interface ExportOut { warnings: Warning[]; path: string }
export interface FileStat { path: string; exists: boolean; size: number }
export interface SystemLimits { cpus: number; openFilesSoft: number | null; openFilesHard: number | null }
export interface AppInfo { version: string; dataDir: string; limits: SystemLimits }
export interface HistoryEntry {
  id: number; ts: number; method: string | null; url: string | null; status: number | null;
  durationMs: number | null; request: Request;
}

// ---- load testing ----
export interface FileSettings {
  dir: string; recursive: boolean; extensions: string[]; perCall: number; fieldName: string;
  seed?: number | null; repeat: boolean;
}
export interface LoadConfig {
  total: number; concurrency: number; timeoutMs?: number | null; rampUpMs: number; delayMs: number;
  maxRps?: number | null; stopErrorRate?: number | null; minCallsForErrorRate?: number;
  files?: FileSettings | null; bodyCap?: number; insecure?: boolean;
}
export interface LoadArgs {
  request: Request; collectionId?: string | null; envId?: string | null; config: LoadConfig;
  name?: string | null; replayRunId?: string | null;
}
export interface Shortage { found: number; needed: number; perCall: number; totalCalls: number; maxCalls: number }
export interface Preflight {
  targetError: string | null; method: string; url: string; auth: string; scanFound: number | null;
  scanBytes: number | null; scanError: string | null; shortage: Shortage | null; warnings: string[];
  limits: SystemLimits; missingVars: string[];
}
export interface SeriesPoint { t: number; rps: number; avgMs: number; p95Ms: number; errors: number }
export interface Latency { min: number; avg: number; p50: number; p90: number; p95: number; p99: number; max: number }
export interface Snapshot {
  total: number; queued: number; inFlight: number; peakInFlight: number; completed: number; remaining: number;
  succeeded: number; failed: number; filesProcessed: number; filesSucceeded: number; filesFailed: number;
  c2xx: number; c3xx: number; c4xx: number; c5xx: number; codes: Record<string, number>;
  networkErrors: number; timeouts: number; fileErrors: number; authRetries: number; bytes: number;
  rpsNow: number; rpsAvg: number; elapsedSecs: number; etaSecs: number | null; latency: Latency; series: SeriesPoint[];
}
export interface LogDetail { request?: RequestInfo | null; responseHeaders: [string, string][]; snippet: string }
export interface LogLine {
  seq: number; tsMs: number; callNo: number | null; event: "login" | "file" | "start" | "response" | "retry" | "error" | "info";
  file: string | null; status: number | null; durationMs: number | null; message: string | null; detail?: LogDetail | null;
}
export interface Tick { runId: string; snapshot: Snapshot; lines: LogLine[]; droppedLines: number; paused: boolean }
export interface RunResult { state: "completed" | "stopped" | "error_rate"; reason: string | null; seed: number | null; summary: Snapshot }
export interface RunMeta {
  id: string; name: string | null; startedAt: number; finishedAt: number | null;
  state: "running" | "completed" | "stopped" | "error_rate" | "interrupted";
  settings: { request: Request; config: LoadConfig; target: { method: string; url: string }; auth: string; replayOf?: string | null; [k: string]: unknown };
  summary: RunResult | null;
}
export interface RunRow {
  callNo: number; startMs: number; files: string[]; fileSize: number; method: string; url: string;
  status: number | null; durationMs: number; respBytes: number; retries: number; error: string | null;
  kind: "ok" | "http_error" | "network" | "timeout" | "file"; snippet: string; headers: string | null;
}
export interface RowQuery {
  offset: number; limit: number; sortBy?: string | null; desc?: boolean;
  filter?: "all" | "2xx" | "3xx" | "4xx" | "5xx" | "errors" | "failed" | null; search?: string | null;
}
export interface LoadState { runId: string; snapshot: Snapshot; paused: boolean; finished: boolean }
export interface StartError { message: string; login?: LoginResult | null }
