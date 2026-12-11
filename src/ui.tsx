// Small shared UI pieces: modal, toasts, tabs, confirm/prompt dialogs, logo.
import { createSignal, For, Show, type JSX } from "solid-js";
import { toasts } from "./store";
import iconUrl from "./assets/volley-icon.svg";
import lockupLight from "./assets/volley-lockup-light.svg";
import lockupDark from "./assets/volley-lockup-dark.svg";

export const LogoIcon = (p: { size?: number }) => <img src={iconUrl} width={p.size ?? 28} height={p.size ?? 28} alt="Volley" draggable={false} />;
export const LogoLockup = (p: { height?: number }) => (
  <>
    <img class="lockup-light" src={lockupLight} height={p.height ?? 40} alt="Volley" draggable={false} />
    <img class="lockup-dark" src={lockupDark} height={p.height ?? 40} alt="Volley" draggable={false} />
  </>
);

export function Modal(p: { title: string; onClose: () => void; children: JSX.Element; footer?: JSX.Element; width?: number; closeOnBackdrop?: boolean }) {
  return (
    <div class="modal-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget && p.closeOnBackdrop !== false) p.onClose(); }}>
      <div class="modal" style={{ width: `${p.width ?? 560}px` }} role="dialog" aria-label={p.title}>
        <div class="modal-head"><h3>{p.title}</h3><button class="btn ghost icon" onClick={p.onClose} aria-label="Close">✕</button></div>
        <div class="modal-body">{p.children}</div>
        <Show when={p.footer}><div class="modal-foot">{p.footer}</div></Show>
      </div>
    </div>
  );
}

export function Tabs<T extends string>(p: { tabs: { id: T; label: string; badge?: string | number | null }[]; value: T; onChange: (v: T) => void; class?: string }) {
  return (
    <div class={`tabs ${p.class ?? ""}`} role="tablist">
      <For each={p.tabs}>{(t) => (
        <button role="tab" aria-selected={p.value === t.id} class={`tab ${p.value === t.id ? "active" : ""}`} onClick={() => p.onChange(t.id)}>
          {t.label}<Show when={t.badge !== undefined && t.badge !== null && t.badge !== ""}><span class="badge">{t.badge}</span></Show>
        </button>
      )}</For>
    </div>
  );
}

export function Toasts() {
  return <div class="toasts"><For each={toasts()}>{(t) => <div class={`toast ${t.kind}`}>{t.text}</div>}</For></div>;
}

// ---- promise-based dialogs ----
type Dlg =
  | { kind: "confirm"; title: string; message: string; ok: string; danger: boolean; resolve: (v: boolean) => void }
  | { kind: "prompt"; title: string; value: string; ok: string; resolve: (v: string | null) => void };
const [dlg, setDlg] = createSignal<Dlg | null>(null);
export const confirmDialog = (message: string, opts: { title?: string; ok?: string; danger?: boolean } = {}) =>
  new Promise<boolean>((resolve) => setDlg({ kind: "confirm", title: opts.title ?? "Confirm", message, ok: opts.ok ?? "OK", danger: opts.danger ?? false, resolve }));
export const promptDialog = (title: string, value = "", ok = "Save") => new Promise<string | null>((resolve) => setDlg({ kind: "prompt", title, value, ok, resolve }));

export function DialogHost() {
  const [text, setText] = createSignal("");
  const close = () => setDlg(null);
  return (
    <Show when={dlg()}>
      {(d) => {
        const cur = d();
        if (cur.kind === "prompt") setText(cur.value);
        return cur.kind === "confirm" ? (
          <Modal title={cur.title} width={440} onClose={() => { cur.resolve(false); close(); }}
            footer={<><button class="btn" onClick={() => { cur.resolve(false); close(); }}>Cancel</button>
              <button class={`btn ${cur.danger ? "danger" : "primary"}`} onClick={() => { cur.resolve(true); close(); }}>{cur.ok}</button></>}>
            <p style={{ "white-space": "pre-wrap" }}>{cur.message}</p>
          </Modal>
        ) : (
          <Modal title={cur.title} width={440} onClose={() => { cur.resolve(null); close(); }}
            footer={<><button class="btn" onClick={() => { cur.resolve(null); close(); }}>Cancel</button>
              <button class="btn primary" onClick={() => { cur.resolve(text()); close(); }}>{cur.ok}</button></>}>
            <input autofocus value={text()} onInput={(e) => setText(e.currentTarget.value)} style={{ width: "100%" }}
              onKeyDown={(e) => { if (e.key === "Enter") { cur.resolve(text()); close(); } }} />
          </Modal>
        );
      }}
    </Show>
  );
}

export function EmptyState(p: { title: string; hint?: string; children?: JSX.Element }) {
  return (
    <div class="empty">
      <LogoIcon size={72} />
      <h3>{p.title}</h3>
      <Show when={p.hint}><p class="muted">{p.hint}</p></Show>
      {p.children}
    </div>
  );
}
