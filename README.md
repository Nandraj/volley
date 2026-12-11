<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/volley-lockup-dark.svg">
    <img src="branding/volley-lockup-light.svg" alt="Volley" height="120">
  </picture>
</p>

<p align="center"><b>Fast, lightweight, fully offline API testing and load testing.</b><br>No accounts. No telemetry. Everything stays on your machine.</p>

<p align="center">
  <img src="branding/volley-icon.svg" alt="Volley app icon" width="96">
  &nbsp;
  <img src="branding/volley-mark-small.svg" alt="Volley small mark" width="96">
  &nbsp;
  <img src="branding/volley-icon-mono.svg" alt="Volley one-colour mark" width="96">
</p>

**Volley** is a desktop app for REST API testing and load testing. It is built with Tauri 2 (Rust) and SolidJS.

> A *volley* is many shots released in quick succession, like many concurrent API calls.
> Our mascot, Zippy, is a small, fast bird that fires them off.

## Branding

| File | Use |
|---|---|
| [`branding/volley-icon.svg`](branding/volley-icon.svg) | App icon (source for all platform icons) |
| [`branding/volley-mark-small.svg`](branding/volley-mark-small.svg) | Face-only mark for 16–32 px (favicon, tray) |
| [`branding/volley-icon-mono.svg`](branding/volley-icon-mono.svg) | One-colour mark for print and watermarks |
| [`branding/volley-lockup-light.svg`](branding/volley-lockup-light.svg) / [`dark`](branding/volley-lockup-dark.svg) | Horizontal logo with the word "Volley", for light and dark backgrounds |

Palette: teal `#14B8A6`, amber `#F59E0B`, navy `#0B1B3A`. Platform icons are generated with `cargo tauri icon branding/volley-icon.svg`.

## Features

**REST client**
- GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS; query params, path variables (`:id`), headers
- Bodies: JSON, raw text, `x-www-form-urlencoded`, multipart form-data, binary
- File upload: one or many files, custom field names, extra form fields, progress bar, streamed from disk
- Environments with `{{variables}}` (environment overrides collection), collections with nested folders, history
- Response viewer: status, time, size, headers, pretty/raw body, search, save to file
- No-code assertions (status, response time, header present, JSON path equals/contains/exists) and a **Run all** pass/fail report
- cURL import/export

**Collections**
- Create, rename, duplicate, delete, reorder, drag requests and folders around
- Collection and folder variables, auth and description; folders and requests inherit auth
- **Collection v2.1 (JSON) and environment JSON import/export** — see [Collection import and export](#collection-import-and-export)

**Authentication** (single requests and load tests)
- Paste a bearer token (editable header and prefix), or a **token endpoint** (URL, method, headers, JSON/form body, token / expiry / refresh-token JSON paths)
- *Test login* shows the response and the extracted token
- Load runs log in once, share the token, and refresh it **once for all workers** on expiry or 401, then retry that call once (counted separately)
- Passwords and tokens are stored in the OS keychain and masked in logs and exports

**Load testing**
- N total calls, C concurrent calls (1 ≤ C ≤ N); a new call starts the moment one finishes
- Optional timeout, ramp-up, delay between calls, max requests/second, stop on error-rate
- File-based runs: pick a folder, shuffle without repeats (optional seed), N × files-per-call vs. files found is checked first — you choose *repeat*, *reduce N* or *cancel*
- Start / pause / resume / stop (stop cancels in-flight calls and keeps partial results)
- Live log (virtualised), counters per status class and exact code, latency min/avg/p50/p90/p95/p99/max, live charts, results table with sort/filter/search, **retry failed only**
- CSV / JSON export (formula-injection safe), summary CSV, run history and run comparison

**Performance design**: 100,000 calls at 500 concurrency without freezing the UI — files are streamed, results are written to SQLite in batches, the UI receives updates every 200 ms, the on-screen log is capped (the full log is on disk), and only a truncated response body is stored (configurable).

## Collection import and export

Import accepts collection **v2.0/v2.1 JSON** and environment JSON (pick files or drag & drop, several at once). A preview shows folder / request / variable counts and warnings before anything is saved. If a collection with the same name exists you choose *Replace*, *Keep both* or *Cancel*; nothing is overwritten silently, and a failed import changes nothing (single transaction).

- Bearer auth maps to Volley's token auth. Other auth types are kept for re-export, flagged as unsupported, and **never sent without auth**.
- Pre-request and test scripts are **never executed**; they are kept unchanged for re-export and listed in the warnings.
- Unsupported items (for example GraphQL bodies) are kept, marked "cannot run" and listed.
- File paths in form-data / binary bodies that do not exist on this machine are flagged so you can re-select them.
- Invalid JSON, an unknown schema version or a v3 (YAML) collection gives a clear error.

Export writes collection v2.1 JSON (a whole collection or one folder) and environment JSON. Everything kept at import (unsupported auth, scripts, disabled entries, unknown fields) is preserved. No-code assertions are written as test scripts marked so Volley can read them back as assertions, without touching your own scripts. Secrets are excluded by default (empty placeholders); including them is an explicit, warned choice. File uploads are exported as local path references.

## Build from source

Prerequisites: Rust (stable), Node.js 20+, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS.

```bash
npm install
npm run tauri dev        # run in development
npm run tauri build      # build installers for the current OS
```

Linux (Debian/Ubuntu) also needs: `libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev`.

## Tests

```bash
cargo test -p volley-core -p volley-storage -p volley-load   # engine, import/export, load engine
cargo test --release -p volley-load --test engine -- --ignored   # 100,000 calls @ 500 concurrency
npm test                                                     # UI helpers
```

The load tests start an in-process local server (`crates/testserver`) with login, token expiry, upload, slow, 400 and 500 routes. You can also run it yourself to try the app:

```bash
cargo run -p volley-testserver -- 8099      # POST /login (user/pass), GET /protected, POST /upload, GET /slow?ms=, GET /status/:code
```

Verified by the test suite: peak in-flight never exceeds C; exactly N calls are made; no file repeats unless chosen; counters match stored rows; the token refreshes once under concurrency; import → export → import yields the same collection; exports validate against the official v2.1 JSON schema; secrets are absent from default exports; scripts are never run; a failed import leaves the database unchanged.

## Releasing

Push a tag to build installers for Windows (per-user NSIS installer, no admin rights needed) and Debian-based Linux (`.deb`) on GitHub Actions:

```bash
git tag v0.1.0 && git push origin v0.1.0
```

## Responsible use

Load test only systems you own or are explicitly authorised to test. Volley asks you to confirm this before every run.

## Licence

MIT — see [LICENSE](LICENSE). Branding assets are in [`branding/`](branding).
