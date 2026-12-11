// Fixed-height virtual scrolling for huge lists/tables: only visible rows are in the DOM.
import { createEffect, createMemo, createSignal, For, onCleanup, onMount, type JSX } from "solid-js";

export interface VirtualRowsProps {
  count: number;
  rowHeight: number;
  overscan?: number;
  renderRow: (index: number) => JSX.Element;
  /** Called (throttled to animation frames) with the visible index range, e.g. to fetch a page. */
  onRange?: (start: number, end: number) => void;
  /** Keep the view pinned to the newest row until the user scrolls up. */
  follow?: boolean;
  class?: string;
  /** Increment to force the scroll position back to the top. */
  resetKey?: unknown;
}

export function VirtualRows(props: VirtualRowsProps) {
  let el!: HTMLDivElement;
  const [top, setTop] = createSignal(0);
  const [h, setH] = createSignal(400);
  let pinned = true;
  const over = () => props.overscan ?? 6;
  const range = createMemo(() => {
    const start = Math.max(0, Math.floor(top() / props.rowHeight) - over());
    const end = Math.min(props.count, Math.ceil((top() + h()) / props.rowHeight) + over());
    return { start, end };
  });
  let raf = 0;
  const onScroll = () => {
    if (raf) return;
    raf = requestAnimationFrame(() => {
      raf = 0;
      setTop(el.scrollTop);
      pinned = el.scrollTop + el.clientHeight >= el.scrollHeight - props.rowHeight * 1.5;
    });
  };
  onMount(() => {
    setH(el.clientHeight);
    const ro = new ResizeObserver(() => setH(el.clientHeight));
    ro.observe(el);
    onCleanup(() => ro.disconnect());
  });
  createEffect(() => {
    const r = range();
    props.onRange?.(r.start, r.end);
  });
  createEffect(() => {
    void props.count;
    if (props.follow && pinned) queueMicrotask(() => { el.scrollTop = el.scrollHeight; setTop(el.scrollTop); });
  });
  createEffect(() => {
    void props.resetKey;
    if (el) { el.scrollTop = 0; setTop(0); }
  });
  const indices = createMemo(() => {
    const r = range();
    return Array.from({ length: Math.max(0, r.end - r.start) }, (_, i) => r.start + i);
  });
  return (
    <div ref={el} class={`vrows ${props.class ?? ""}`} onScroll={onScroll} style={{ overflow: "auto", position: "relative" }}>
      <div style={{ height: `${props.count * props.rowHeight}px`, position: "relative" }}>
        <div style={{ position: "absolute", top: `${range().start * props.rowHeight}px`, left: 0, right: 0 }}>
          <For each={indices()}>{(i) => <div style={{ height: `${props.rowHeight}px` }} class="vrow">{props.renderRow(i)}</div>}</For>
        </div>
      </div>
    </div>
  );
}
