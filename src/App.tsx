import { createSignal, For, onCleanup, onMount, Show, Match, Switch } from "solid-js";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api } from "./api";
import { LogoIcon, LogoLockup, Modal, Toasts, DialogHost } from "./ui";
import { activeEnvId, chooseEnv, environments, fail, importPaths, refreshAll, setImportPaths, setShowEnvManager, setShowVault, setView, showEnvManager, showVault, view, pickImportFiles, type View } from "./store";
import type { AppInfo } from "./types";
import { Sidebar } from "./features/sidebar/Sidebar";
import { ImportDialog } from "./features/sidebar/ImportDialog";
import { EnvManagerDialog } from "./features/sidebar/EnvManager";
import { VaultDialog } from "./features/sidebar/VaultDialog";
import { persistTabsAutomatically, restoreTabs } from "./features/rest/tabsStore";
import { RestWorkspace } from "./features/rest/RestWorkspace";
import { LoadWorkspace } from "./features/load/LoadWorkspace";
import { RunsWorkspace } from "./features/load/RunsWorkspace";

const NAV: { id: View; label: string; icon: string }[] = [
  { id: "rest", label: "Requests", icon: "M4 6h16M4 12h16M4 18h10" },
  { id: "load", label: "Load", icon: "M3 17l5-6 4 4 8-10M15 5h5v5" },
  { id: "runs", label: "Runs", icon: "M4 5h16v14H4zM4 10h16M10 10v9" },
];

export function App() {
  const [about, setAbout] = createSignal<AppInfo | null>(null);
  const [showAbout, setShowAbout] = createSignal(false);
  const [dragging, setDragging] = createSignal(false);
  persistTabsAutomatically();
  onMount(async () => {
    // if loading fails, tabs are left alone on disk rather than being rewritten from a half-loaded state
    try { await refreshAll(); await restoreTabs(); } catch (e) { fail(e, "Could not load data: "); }
    setAbout(await api.appInfo().catch(() => null));
    const un = await getCurrentWebview().onDragDropEvent((ev) => {
      const p = ev.payload;
      if (p.type === "enter" || p.type === "over") setDragging(true);
      else if (p.type === "leave") setDragging(false);
      else if (p.type === "drop") {
        setDragging(false);
        const files = p.paths.filter((f) => /\.json$/i.test(f));
        if (files.length) setImportPaths(files);
      }
    });
    onCleanup(un);
  });
  return (
    <div class={`app ${view() === "rest" ? "" : "no-side"} ${dragging() ? "dropzone-active" : ""}`}>
      <nav class="rail">
        <div style={{ margin: "2px 0 8px" }}><LogoIcon size={34} /></div>
        <For each={NAV}>{(n) => (
          <button class={`nav ${view() === n.id ? "active" : ""}`} onClick={() => setView(n.id)} title={n.label}>
            <svg viewBox="0 0 24 24"><path d={n.icon} /></svg>{n.label}
          </button>
        )}</For>
        <div class="grow" />
        <button class="nav" onClick={() => setShowAbout(true)} title="About Volley">
          <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" /><path d="M12 11v6M12 7.5v.5" /></svg>About
        </button>
      </nav>
      <Show when={view() === "rest"}><Sidebar /></Show>
      <main class="main">
        <div class="topbar">
          <h1>{view() === "rest" ? "Requests" : view() === "load" ? "Load test" : "Runs"}</h1>
          <div class="grow" />
          <label class="muted" for="env-select">Environment</label>
          <select id="env-select" value={activeEnvId() ?? ""} onChange={(e) => chooseEnv(e.currentTarget.value || null)}>
            <option value="">No environment</option>
            <For each={environments}>{(e) => <option value={e.id}>{e.name}</option>}</For>
          </select>
          <button class="btn" onClick={() => setShowEnvManager(true)}>Manage…</button>
          <button class="btn" onClick={() => setShowVault(true)} title="Secrets and global variables shared by every collection and environment">Vault…</button>
          <button class="btn" onClick={() => void pickImportFiles()}>Import…</button>
        </div>
        <div class="workspace">
          <Switch>
            <Match when={view() === "rest"}><RestWorkspace /></Match>
            <Match when={view() === "load"}><LoadWorkspace /></Match>
            <Match when={view() === "runs"}><RunsWorkspace /></Match>
          </Switch>
        </div>
      </main>
      <Show when={importPaths()}>{(p) => <ImportDialog paths={p()} onClose={() => setImportPaths(null)} />}</Show>
      <Show when={showEnvManager()}><EnvManagerDialog onClose={() => setShowEnvManager(false)} /></Show>
      <Show when={showVault()}><VaultDialog onClose={() => setShowVault(false)} /></Show>
      <Show when={showAbout()}>
        <Modal title="About Volley" width={440} onClose={() => setShowAbout(false)}>
          <div class="col" style={{ "align-items": "center", "text-align": "center" }}>
            <LogoLockup height={64} />
            <p>A fast, lightweight desktop app for REST API testing and load testing.<br />Fully offline. No accounts. No telemetry. Everything stays on this machine.</p>
            <table class="about-table">
              <tbody>
                <tr><td class="muted">Version</td><td>{about()?.version ?? "…"}</td></tr>
                <tr><td class="muted">Developer</td><td>Nandraj Rathod</td></tr>
                <tr><td class="muted">Licence</td><td>MIT, free to use</td></tr>
                <tr><td class="muted">Data folder</td><td class="mono" style={{ "word-break": "break-all" }}>{about()?.dataDir ?? ""}</td></tr>
              </tbody>
            </table>
            <p class="muted">© 2026 Nandraj Rathod</p>
          </div>
        </Modal>
      </Show>
      <Toasts />
      <DialogHost />
    </div>
  );
}
