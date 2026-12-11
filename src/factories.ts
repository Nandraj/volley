import type { Assertion, AssertionKind, Auth, Collection, Folder, KeyVal, Request, RequestNode, TokenEndpoint, Variable } from "./types";

export const uid = (): string => crypto.randomUUID();

export const kv = (key = "", value = ""): KeyVal => ({ key, value, enabled: true });
export const variable = (key = "", value = "", secret = false): Variable => ({ key, value, enabled: true, secret, ...(secret ? { secretRef: uid() } : {}) });

export function newRequest(name = "New request"): Request {
  return { id: uid(), name, description: "", method: "GET", url: "", query: [], pathVars: [], headers: [], body: { mode: "none" }, auth: { type: "inherit" }, assertions: [], scripts: [] };
}
export const asNode = (r: Request): RequestNode => ({ ...r, type: "request" });
export function newFolder(name = "New folder"): Folder {
  return { type: "folder", id: uid(), name, description: "", auth: { type: "inherit" }, variables: [], children: [], scripts: [] };
}
export function newCollection(name = "New collection"): Collection {
  return { id: uid(), name, description: "", variables: [], auth: { type: "none" }, children: [], scripts: [] };
}
export function newAssertion(kind: AssertionKind["kind"] = "statusEquals"): Assertion {
  const base = { id: uid(), enabled: true };
  switch (kind) {
    case "statusEquals": return { ...base, kind, value: 200 };
    case "responseTimeUnder": return { ...base, kind, ms: 500 };
    case "headerPresent": return { ...base, kind, name: "Content-Type" };
    case "jsonPathEquals": return { ...base, kind, path: "$.id", value: "" };
    case "jsonPathContains": return { ...base, kind, path: "$.items", value: "" };
    case "jsonPathExists": return { ...base, kind, path: "$.id" };
  }
}
export function newTokenEndpoint(): TokenEndpoint {
  return {
    url: "", method: "POST", headers: [], encoding: "json",
    fields: [{ key: "username", value: "", secret: false }, { key: "password", value: "", secret: true, secretRef: uid() }],
    tokenPath: "$.access_token", expiryPath: null, refreshTokenPath: null, refreshField: "refresh_token",
    header: "Authorization", prefix: "Bearer ",
  };
}
export function newBearer(): Auth {
  return { type: "bearer", token: { value: "", secretRef: uid() }, header: "Authorization", prefix: "Bearer " };
}
export const METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"] as const;
