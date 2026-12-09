import { Decoration, WidgetType, ViewPlugin } from "@codemirror/view";
import { syntaxTree } from "@codemirror/language";

class ImageWidget extends WidgetType {
  constructor(src) {
    super();
    this.src = src;
  }
  eq(other) {
    return other.src === this.src;
  }
  toDOM() {
    const img = document.createElement("img");
    img.src = this.src;
    img.className = "cm-img";
    img.loading = "lazy";
    return img;
  }
}

class BulletWidget extends WidgetType {
  toDOM() {
    const dot = document.createElement("span");
    dot.className = "cm-bullet";
    return dot;
  }
}

class TaskWidget extends WidgetType {
  constructor(checked, from, to) {
    super();
    this.checked = checked;
    this.from = from;
    this.to = to;
  }
  eq(other) {
    return other.checked === this.checked && other.from === this.from && other.to === this.to;
  }
  toDOM(view) {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = this.checked;
    box.className = "cm-taskbox";
    box.addEventListener("mousedown", (e) => e.stopPropagation());
    box.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      view.dispatch({
        changes: { from: this.from, to: this.to, insert: this.checked ? "[ ]" : "[x]" },
      });
    });
    return box;
  }
  ignoreEvent() {
    return false;
  }
}

function build(view) {
  const deco = [];
  const sel = view.state.selection;
  const cursorLine = view.state.doc.lineAt(sel.main.head).number;

  const overlapsSelection = (from, to) =>
    sel.ranges.some((r) => r.from < to && r.to > from);

  for (const { from, to } of view.visibleRanges) {
    syntaxTree(view.state).iterate({
      from,
      to,
      enter: (node) => {
        const name = node.name;
        const start = node.from;
        const end = node.to;
        if (start === end) return;
        const line = view.state.doc.lineAt(start);
        const activeLine = line.number === cursorLine || overlapsSelection(start, end);

        const heading = /^ATXHeading([1-6])$/.exec(name);
        if (heading) {
          deco.push(Decoration.line({ class: `cm-h${heading[1]}` }).range(line.from));
          return;
        }
        switch (name) {
          case "ListItem":
            deco.push(Decoration.line({ class: "cm-list-item" }).range(line.from));
            break;
          case "ListMark": {
            if (activeLine) break;
            const item = node.node.parent;
            const listType = item && item.parent ? item.parent.name : "";
            const rawLine = view.state.doc.lineAt(start).text;
            if (/^\s*[-*+]\s+\[[ xX]\]/.test(rawLine)) {
              deco.push(Decoration.replace({}).range(start, end));
            } else if (listType === "BulletList") {
              deco.push(Decoration.replace({ widget: new BulletWidget() }).range(start, end));
            }
            break;
          }
          case "TaskMarker": {
            if (activeLine) break;
            const checked = /x/i.test(view.state.doc.sliceString(start, end));
            deco.push(
              Decoration.replace({ widget: new TaskWidget(checked, start, end) }).range(start, end)
            );
            break;
          }
          case "HeaderMark":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "StrongEmphasis":
            deco.push(Decoration.mark({ class: "cm-strong" }).range(start, end));
            break;
          case "EmphasisMark":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "Emphasis":
            deco.push(Decoration.mark({ class: "cm-em" }).range(start, end));
            break;
          case "InlineCode":
            deco.push(Decoration.mark({ class: "cm-code" }).range(start, end));
            break;
          case "CodeMark":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "Link":
            deco.push(Decoration.mark({ class: "cm-link" }).range(start, end));
            break;
          case "LinkMark":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "URL":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "Blockquote":
            deco.push(Decoration.line({ class: "cm-quote" }).range(line.from));
            break;
          case "Image": {
            if (activeLine) break;
            const raw = view.state.doc.sliceString(start, end);
            const m = /!\[[^\]]*\]\(([^)\s]+)/.exec(raw);
            if (m && (m[1].startsWith("http") || m[1].startsWith("/"))) {
              deco.push(Decoration.replace({ widget: new ImageWidget(m[1]) }).range(start, end));
            }
            break;
          }
          default:
            break;
        }
      },
    });

    // Wiki links: [[page]] / [[page|label]]
    const text = view.state.doc.sliceString(from, to);
    const re = /\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g;
    let match;
    while ((match = re.exec(text))) {
      const start = from + match.index;
      const end = start + match[0].length;
      const line = view.state.doc.lineAt(start);
      if (line.number === cursorLine || overlapsSelection(start, end)) continue;
      deco.push(Decoration.mark({ class: "cm-wikilink" }).range(start, end));
    }
  }

  return Decoration.set(deco, true);
}

export const livePreview = ViewPlugin.fromClass(
  class {
    constructor(view) {
      this.decorations = build(view);
    }
    update(update) {
      if (update.docChanged || update.selectionSet || update.viewportChanged) {
        this.decorations = build(update.view);
      }
    }
  },
  { decorations: (v) => v.decorations }
);
