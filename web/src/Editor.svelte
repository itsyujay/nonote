<script>
  import { onMount, afterUpdate } from "svelte";
  import { EditorState, Compartment } from "@codemirror/state";
  import { EditorView, keymap, drawSelection, highlightActiveLine } from "@codemirror/view";
  import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
  import { markdown } from "@codemirror/lang-markdown";
  import { GFM } from "@lezer/markdown";
  import { syntaxTree } from "@codemirror/language";
  import { livePreview } from "./livePreview.js";

  export let value = "";
  export let onChange = () => {};
  export let source = false;

  let host;
  let view;
  let suppress = false;
  let lastSource = source;
  const previewCompartment = new Compartment();

  function linkAt(v, pos) {
    const tree = syntaxTree(v.state);
    for (let n = tree.resolveInner(pos, 1); n; n = n.parent) {
      if (n.name === "Link") {
        const raw = v.state.sliceDoc(n.from, n.to);
        const m = /\]\(\s*([^)\s]+)/.exec(raw);
        if (m) return { url: m[1], wiki: false };
      }
      if (n.name === "URL" || n.name === "Autolink") {
        const raw = v.state.sliceDoc(n.from, n.to);
        const m = /<?((?:https?|mailto):[^>\s]+)>?/i.exec(raw);
        if (m) return { url: m[1], wiki: false };
      }
    }
    const line = v.state.doc.lineAt(pos);
    const re = /\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g;
    let m;
    while ((m = re.exec(line.text))) {
      const from = line.from + m.index;
      const to = from + m[0].length;
      if (pos >= from && pos <= to) return { url: m[1].trim(), wiki: true };
    }
    return null;
  }

  function openLink(url, wiki) {
    if (/^(https?:|mailto:)/i.test(url)) {
      window.open(url, "_blank", "noopener");
      return;
    }
    if (url.startsWith("#/")) {
      location.hash = url.slice(1);
      return;
    }
    if (url.startsWith("#")) {
      location.hash = url;
      return;
    }
    if (url.startsWith("/files/")) {
      window.open(url, "_blank", "noopener");
      return;
    }
    let target = url.replace(/^\//, "");
    if (wiki && !target.endsWith(".md")) target += ".md";
    if (!target.endsWith(".md")) target += ".md";
    location.hash = "#/note/" + encodeURIComponent(target);
  }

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
          markdown({ extensions: [GFM] }),
          previewCompartment.of(source ? [] : livePreview),
          EditorView.domEventHandlers({
            mousedown(event, v) {
              if (event.button !== 0) return false;
              const pos = v.posAtCoords({ x: event.clientX, y: event.clientY });
              if (pos == null) return false;
              const target = linkAt(v, pos);
              if (!target) return false;
              const line = v.state.doc.lineAt(pos).number;
              const active = v.state.doc.lineAt(v.state.selection.main.head).number;
              const touch = window.matchMedia("(max-width: 760px)").matches;
              if (line === active && !(event.metaKey || event.ctrlKey) && !touch) return false;
              event.preventDefault();
              openLink(target.url, target.wiki);
              return true;
            },
          }),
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
              ".cm-scroller": {
                overflow: "auto",
                fontFamily: "var(--sans)",
              },
              ".cm-content": {
                padding: "36px 0 42vh",
                maxWidth: "840px",
                margin: "0 auto",
                fontFamily: "var(--sans)",
                fontSize: "16px",
                lineHeight: "1.8",
                caretColor: "var(--text)",
              },
              ".cm-line": { padding: "0 var(--editor-pad)" },
              ".cm-activeLine": { backgroundColor: "transparent" },
              ".cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection": {
                backgroundColor: "var(--accent-soft)",
              },
              "&.cm-focused": { outline: "none" },
              ".cm-cursor": { borderLeftColor: "var(--text)" },
            },
            { dark: document.documentElement.dataset.theme === "dark" }
          ),
        ],
      }),
    });
  }

  onMount(() => {
    view = makeView();
    const onTaskMouseDown = (event) => {
      const el = event.target;
      if (!(el instanceof Element)) return;
      const editable = el.closest("[data-edit-from]");
      if (editable) {
        event.preventDefault();
        event.stopPropagation();
        const from = Number(editable.dataset.editFrom);
        view.dispatch({ selection: { anchor: from }, scrollIntoView: true });
        view.focus();
        return;
      }
      const box = el.closest(".cm-taskbox");
      if (!box) return;
      event.preventDefault();
      event.stopPropagation();
      const from = Number(box.dataset.from);
      const to = Number(box.dataset.to);
      const checked = box.dataset.checked === "1";
      view.dispatch({ changes: { from, to, insert: checked ? "[ ]" : "[x]" } });
    };
    host.addEventListener("mousedown", onTaskMouseDown, true);
    return () => {
      host.removeEventListener("mousedown", onTaskMouseDown, true);
      view.destroy();
      view = null;
    };
  });

  afterUpdate(() => {
    if (!view) return;
    if (source !== lastSource) {
      lastSource = source;
      view.dispatch({
        effects: previewCompartment.reconfigure(source ? [] : livePreview),
      });
    }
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
