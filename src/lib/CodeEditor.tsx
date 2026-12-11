// CodeMirror 6 wrapper (editor and read-only viewer).
import { createEffect, onCleanup, onMount } from "solid-js";
import { EditorState, Compartment } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine, placeholder as cmPlaceholder } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { syntaxHighlighting, HighlightStyle, bracketMatching, foldGutter, indentOnInput } from "@codemirror/language";
import { search, searchKeymap, openSearchPanel, highlightSelectionMatches } from "@codemirror/search";
import { json } from "@codemirror/lang-json";
import { xml } from "@codemirror/lang-xml";
import { html } from "@codemirror/lang-html";
import { javascript } from "@codemirror/lang-javascript";
import { tags as t } from "@lezer/highlight";

export type Lang = "json" | "xml" | "html" | "javascript" | "text";
export interface EditorHandle { openSearch(): void; view: EditorView }

const style = HighlightStyle.define([
  { tag: t.propertyName, color: "var(--syn-key)" },
  { tag: [t.string, t.special(t.string)], color: "var(--syn-string)" },
  { tag: [t.number, t.bool, t.null], color: "var(--syn-number)" },
  { tag: [t.keyword, t.operator], color: "var(--syn-keyword)" },
  { tag: [t.tagName, t.angleBracket], color: "var(--syn-key)" },
  { tag: t.attributeName, color: "var(--syn-number)" },
  { tag: t.comment, color: "var(--muted)", fontStyle: "italic" },
]);

const theme = EditorView.theme({
  "&": { height: "100%", backgroundColor: "var(--bg-input)", color: "var(--text)", fontSize: "12.5px" },
  ".cm-content": { fontFamily: "var(--mono)", caretColor: "var(--accent)" },
  ".cm-gutters": { backgroundColor: "var(--bg-panel)", color: "var(--muted)", border: "none" },
  ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--accent) 8%, transparent)" },
  ".cm-activeLineGutter": { backgroundColor: "transparent" },
  "&.cm-focused": { outline: "none" },
  ".cm-selectionBackground, &.cm-focused .cm-selectionBackground": { backgroundColor: "color-mix(in srgb, var(--accent) 30%, transparent) !important" },
  ".cm-panels": { backgroundColor: "var(--bg-panel)", color: "var(--text)", borderColor: "var(--border)" },
  ".cm-panel input, .cm-panel button": { fontSize: "12px" },
  ".cm-searchMatch": { backgroundColor: "color-mix(in srgb, var(--amber) 35%, transparent)" },
  ".cm-scroller": { overflow: "auto" },
});

const langExt = (l: Lang) => (l === "json" ? [json()] : l === "xml" ? [xml()] : l === "html" ? [html()] : l === "javascript" ? [javascript()] : []);

export function CodeEditor(props: {
  value: string;
  onChange?: (v: string) => void;
  language?: Lang;
  readOnly?: boolean;
  wrap?: boolean;
  placeholder?: string;
  class?: string;
  onReady?: (h: EditorHandle) => void;
}) {
  let host!: HTMLDivElement;
  let view: EditorView;
  const langC = new Compartment();
  const roC = new Compartment();
  const wrapC = new Compartment();
  onMount(() => {
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: props.value,
        extensions: [
          lineNumbers(), foldGutter(), history(), indentOnInput(), bracketMatching(), highlightActiveLine(), highlightSelectionMatches(),
          search({ top: true }), syntaxHighlighting(style), theme,
          keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, indentWithTab]),
          langC.of(langExt(props.language ?? "text")),
          roC.of(EditorState.readOnly.of(!!props.readOnly)),
          wrapC.of(props.wrap ? EditorView.lineWrapping : []),
          props.placeholder ? cmPlaceholder(props.placeholder) : [],
          EditorView.updateListener.of((u) => {
            if (u.docChanged) props.onChange?.(u.state.doc.toString());
          }),
        ],
      }),
    });
    props.onReady?.({ openSearch: () => openSearchPanel(view), view });
  });
  createEffect(() => {
    const v = props.value;
    if (view && v !== view.state.doc.toString()) view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: v } });
  });
  createEffect(() => view?.dispatch({ effects: langC.reconfigure(langExt(props.language ?? "text")) }));
  createEffect(() => view?.dispatch({ effects: roC.reconfigure(EditorState.readOnly.of(!!props.readOnly)) }));
  createEffect(() => view?.dispatch({ effects: wrapC.reconfigure(props.wrap ? EditorView.lineWrapping : []) }));
  onCleanup(() => view?.destroy());
  return <div ref={host} class={`code-editor ${props.class ?? ""}`} />;
}
