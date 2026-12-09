import { Decoration, WidgetType, EditorView } from "@codemirror/view";
import { StateField } from "@codemirror/state";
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
  toDOM() {
    const box = document.createElement("span");
    box.className = "cm-taskbox" + (this.checked ? " checked" : "");
    box.dataset.from = String(this.from);
    box.dataset.to = String(this.to);
    box.dataset.checked = this.checked ? "1" : "0";
    box.setAttribute("aria-hidden", "true");
    return box;
  }
}

function appendInline(parent, text) {
  const re = /(`[^`]+`|\*\*[^*]+\*\*|~~[^~]+~~|\*[^*]+\*|_[^_]+_|\[[^\]]+\]\([^)]+\)|\[\[[^\]]+\]\])/g;
  let last = 0;
  let m;
  while ((m = re.exec(text))) {
    if (m.index > last) parent.appendChild(document.createTextNode(text.slice(last, m.index)));
    const tok = m[0];
    if (tok.startsWith("`")) {
      const el = document.createElement("code");
      el.textContent = tok.slice(1, -1);
      parent.appendChild(el);
    } else if (tok.startsWith("**")) {
      const el = document.createElement("strong");
      el.textContent = tok.slice(2, -2);
      parent.appendChild(el);
    } else if (tok.startsWith("~~")) {
      const el = document.createElement("s");
      el.textContent = tok.slice(2, -2);
      parent.appendChild(el);
    } else if (tok.startsWith("*")) {
      const el = document.createElement("em");
      el.textContent = tok.slice(1, -1);
      parent.appendChild(el);
    } else if (tok.startsWith("_")) {
      const el = document.createElement("em");
      el.textContent = tok.slice(1, -1);
      parent.appendChild(el);
    } else if (tok.startsWith("[[")) {
      const inner = tok.slice(2, -2);
      const [target, label] = inner.split("|");
      const el = document.createElement("span");
      el.className = "cm-wikilink";
      el.textContent = label || target;
      parent.appendChild(el);
    } else if (tok.startsWith("[")) {
      const mm = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(tok);
      if (mm) {
        const a = document.createElement("a");
        a.textContent = mm[1];
        a.href = mm[2];
        a.rel = "noopener";
        parent.appendChild(a);
      } else {
        parent.appendChild(document.createTextNode(tok));
      }
    }
    last = m.index + tok.length;
  }
  if (last < text.length) parent.appendChild(document.createTextNode(text.slice(last)));
}

class TableWidget extends WidgetType {
  constructor(raw, from) {
    super();
    this.raw = raw;
    this.from = from;
  }
  eq(other) {
    return other.raw === this.raw && other.from === this.from;
  }
  toDOM() {
    const wrap = document.createElement("div");
    wrap.className = "cm-table-wrap";
    wrap.dataset.editFrom = String(this.from);
    const table = document.createElement("table");
    const lines = this.raw.trim().split("\n").filter((l) => l.trim());
    const cells = (line) =>
      line
        .trim()
        .replace(/^\|/, "")
        .replace(/\|$/, "")
        .replace(/\\\|/g, "\u0000")
        .split("|")
        .map((c) => c.trim().replace(/\u0000/g, "|"));
    if (lines.length) {
      const thead = document.createElement("thead");
      const tr = document.createElement("tr");
      for (const cell of cells(lines[0])) {
        const th = document.createElement("th");
        appendInline(th, cell);
        tr.appendChild(th);
      }
      thead.appendChild(tr);
      table.appendChild(thead);
    }
    const tbody = document.createElement("tbody");
    for (const line of lines.slice(2)) {
      const tr = document.createElement("tr");
      for (const cell of cells(line)) {
        const td = document.createElement("td");
        appendInline(td, cell);
        tr.appendChild(td);
      }
      tbody.appendChild(tr);
    }
    table.appendChild(tbody);
    wrap.appendChild(table);
    return wrap;
  }
  ignoreEvent() {
    return false;
  }
}

class CodeWidget extends WidgetType {
  constructor(raw, from) {
    super();
    this.raw = raw;
    this.from = from;
  }
  eq(other) {
    return other.raw === this.raw && other.from === this.from;
  }
  toDOM() {
    const pre = document.createElement("pre");
    pre.className = "cm-codeblock";
    pre.dataset.editFrom = String(this.from);
    const lines = this.raw.split("\n");
    const body = lines[lines.length - 1].trim().startsWith("```")
      ? lines.slice(1, -1)
      : lines.slice(1);
    pre.textContent = body.join("\n");
    return pre;
  }
  ignoreEvent() {
    return false;
  }
}

class HrWidget extends WidgetType {
  constructor(from) {
    super();
    this.from = from;
  }
  eq(other) {
    return other.from === this.from;
  }
  toDOM() {
    const hr = document.createElement("hr");
    hr.className = "cm-hr";
    hr.dataset.editFrom = String(this.from);
    return hr;
  }
  ignoreEvent() {
    return false;
  }
}

function build(state) {
  const deco = [];
  const sel = state.selection;
  const cursorLine = state.doc.lineAt(sel.main.head).number;

  const overlapsSelection = (from, to) =>
    sel.ranges.some((r) => r.from < to && r.to > from);

  for (const { from, to } of [{ from: 0, to: state.doc.length }]) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (node) => {
        const name = node.name;
        const start = node.from;
        const end = node.to;
        if (start === end) return;
        const line = state.doc.lineAt(start);
        const endLine = state.doc.lineAt(end).number;
        const activeLine = false;
        const activeBlock = false;

        const heading = /^ATXHeading([1-6])$/.exec(name);
        if (heading) {
          deco.push(Decoration.line({ class: `cm-h${heading[1]}` }).range(line.from));
          return;
        }
        if (name === "FencedCode") {
          if (!activeBlock) {
            deco.push(
              Decoration.replace({
                widget: new CodeWidget(state.doc.sliceString(start, end), start),
                block: true,
              }).range(start, end)
            );
            return false;
          }
        }
        if (name === "Table") {
          if (!activeBlock) {
            deco.push(
              Decoration.replace({
                widget: new TableWidget(state.doc.sliceString(start, end), start),
                block: true,
              }).range(start, end)
            );
            return false;
          }
        }
        if (name === "HorizontalRule") {
          deco.push(Decoration.line({ class: "cm-hr-line" }).range(line.from));
          if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
        }
        switch (name) {
          case "ListItem": {
            const list = node.node.parent ? node.node.parent.name : "";
            const cls = list === "OrderedList" ? "cm-ol-item" : "cm-list-item";
            deco.push(Decoration.line({ class: cls }).range(line.from));
            break;
          }
          case "ListMark": {
            if (activeLine) break;
            const item = node.node.parent;
            const listType = item && item.parent ? item.parent.name : "";
            const rawLine = state.doc.lineAt(start).text;
            if (/^\s*[-*+]\s+\[[ xX]\]/.test(rawLine)) {
              deco.push(Decoration.replace({}).range(start, end));
            } else if (listType === "BulletList") {
              deco.push(Decoration.replace({ widget: new BulletWidget() }).range(start, end));
            }
            break;
          }
          case "TaskMarker": {
            if (activeLine) break;
            const checked = /x/i.test(state.doc.sliceString(start, end));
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
          case "Strikethrough":
            deco.push(Decoration.mark({ class: "cm-strike" }).range(start, end));
            break;
          case "StrikethroughMark":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "Link": {
            const raw = state.doc.sliceString(start, end);
            const m = /^\[([^\]]*)\]/.exec(raw);
            if (m && m[1].length) {
              deco.push(
                Decoration.mark({ class: "cm-link" }).range(start + 1, start + 1 + m[1].length)
              );
            }
            break;
          }
          case "LinkMark":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "QuoteMark":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "URL":
            if (!activeLine) deco.push(Decoration.replace({}).range(start, end));
            break;
          case "Blockquote":
            for (let n = line.number; n <= endLine; n++) {
              deco.push(Decoration.line({ class: "cm-quote" }).range(state.doc.line(n).from));
            }
            break;
          case "Image": {
            if (activeLine) break;
            const raw = state.doc.sliceString(start, end);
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
    const text = state.doc.sliceString(from, to);
    const re = /\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g;
    let match;
    while ((match = re.exec(text))) {
      const start = from + match.index;
      const end = start + match[0].length;
      const line = state.doc.lineAt(start);
      deco.push(Decoration.replace({}).range(start, start + 2));
      deco.push(Decoration.replace({}).range(end - 2, end));
      deco.push(Decoration.mark({ class: "cm-wikilink" }).range(start + 2, end - 2));
    }
  }

  return Decoration.set(deco, true);
}

export const livePreview = StateField.define({
  create(state) {
    return build(state);
  },
  update(deco, tr) {
    if (tr.docChanged || tr.selection) return build(tr.state);
    return deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});
