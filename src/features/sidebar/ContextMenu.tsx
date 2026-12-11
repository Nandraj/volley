import { createSignal, For, onCleanup, onMount, Show } from "solid-js";

export interface MenuItem { label?: string; onClick?: () => void; danger?: boolean; sep?: boolean }
const [menu, setMenu] = createSignal<{ x: number; y: number; items: MenuItem[] } | null>(null);

export function showMenu(x: number, y: number, items: MenuItem[]): void { setMenu({ x, y, items }); }
export function showMenuAt(el: HTMLElement, items: MenuItem[]): void {
  const r = el.getBoundingClientRect();
  setMenu({ x: r.left, y: r.bottom + 2, items });
}
export const closeMenu = () => setMenu(null);

export function MenuHost() {
  let ref: HTMLDivElement | undefined;
  onMount(() => {
    const off = (e: Event) => { if (!(e.target instanceof Node) || !ref?.contains(e.target)) setMenu(null); };
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") setMenu(null); };
    window.addEventListener("mousedown", off, true);
    window.addEventListener("blur", closeMenu);
    window.addEventListener("keydown", key);
    window.addEventListener("resize", closeMenu);
    onCleanup(() => {
      window.removeEventListener("mousedown", off, true); window.removeEventListener("blur", closeMenu);
      window.removeEventListener("keydown", key); window.removeEventListener("resize", closeMenu);
    });
  });
  return (
    <Show when={menu()}>{(m) => (
      <div class="ctx-menu" role="menu" ref={(el) => { ref = el; queueMicrotask(() => {
        const r = el.getBoundingClientRect();
        el.style.left = `${Math.max(4, Math.min(m().x, window.innerWidth - r.width - 4))}px`;
        el.style.top = `${Math.max(4, Math.min(m().y, window.innerHeight - r.height - 4))}px`;
        el.querySelector("button")?.focus();
      }); }} style={{ left: `${m().x}px`, top: `${m().y}px` }}>
        <For each={m().items}>{(it) => it.sep ? <hr /> : (
          <button role="menuitem" classList={{ danger: it.danger }} onClick={() => { closeMenu(); it.onClick?.(); }}>{it.label}</button>
        )}</For>
      </div>
    )}</Show>
  );
}
