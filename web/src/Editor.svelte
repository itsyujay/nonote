<script>
  import { onMount, afterUpdate } from "svelte";
  import { EditorState } from "@codemirror/state";
  import { EditorView, keymap, drawSelection, highlightActiveLine } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
  import { markdown } from "@codemirror/lang-markdown";
  import { livePreview } from "./livePreview.js";

  export let value = "";
  export let onChange = () => {};

  let host;
  let view;
  let suppress = false;

  function makeView() {
    return new EditorView({
      parent: host,
      state: EditorState.create({
        doc: value,
        extensions: [
          history(),
          drawSelection(),
          highlightActiveLine(),
          EditorView.lineWrapping,
          keymap.of([...defaultKeymap, ...historyKeymap, indentWithTab]),
          markdown(),
          livePreview,
          EditorView.updateListener.of((u) => {
            if (u.docChanged && !suppress) onChange(u.state.doc.toString());
          }),
          EditorView.theme(
            {
              "&": {
                height: "100%",
                backgroundColor: "transparent",
                color: "var(--text)",
              },
              ".cm-scroller": { overflow: "auto", fontFamily: "var(--mono)" },
              ".cm-content": { padding: "18px 0 40vh", caretColor: "var(--text)" },
              ".cm-line": { padding: "0 max(18px, 6vw)" },
              ".cm-activeLine": { backgroundColor: "transparent" },
              ".cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection": {
                backgroundColor: "var(--accent-soft)",
              },
              "&.cm-focused": { outline: "none" },
              ".cm-cursor": { borderLeftColor: "var(--text)" },
            },
            { dark: false }
          ),
        ],
      }),
    });
  }

  onMount(() => {
    view = makeView();
    return () => {
      view.destroy();
      view = null;
    };
  });

  afterUpdate(() => {
    if (!view) return;
    const doc = view.state.doc.toString();
    if (value !== doc) {
      suppress = true;
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: value } });
      suppress = false;
    }
  });

  export function focus() {
    if (view) view.focus();
  }

  export function insert(text) {
    if (!view) return;
    const { from, to } = view.state.selection.main;
    view.dispatch({
      changes: { from, to, insert: text },
      selection: { anchor: from + text.length },
    });
    view.focus();
  }
</script>

<div class="cm-host" bind:this={host}></div>

<style>
  .cm-host {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .cm-host :global(.cm-editor) {
    flex: 1;
  }
</style>
