<script>
  import { afterUpdate, tick } from "svelte";
  import { parse, serialize, inlineToHtml, htmlToInline } from "./parser.js";

  export let value = "";
  export let onChange = () => {};
  export let source = false;
  export let space = "";
  export let onUpload = null;
  export let onWiki = null;
  export let onPreview = null;

  let root;
  let blocks = parse(value);
  let lastEmitted = value;
  let composing = false;
  let timer;
  let nid = 1;
  let expected = null;
  let history = [];
  let future = [];
  let currentSnapshot = serialize(blocks);
  let activeCell = null;
  let allRange = null;

  function record() {
    if (history[history.length - 1] !== currentSnapshot) {
      history.push(currentSnapshot);
      if (history.length > 100) history.shift();
      future = [];
    }
  }

  function commit() {
    record();
    const md = serialize(blocks);
    expected = md;
    lastEmitted = md;
    currentSnapshot = md;
    onChange(md);
  }

  function applySnapshot(md) {
    blocks = parse(md);
    currentSnapshot = md;
    expected = md;
    lastEmitted = md;
    onChange(md);
    focusBlock(blocks[0] && blocks[0].id, "end");
  }

  function undo() {
    if (!history.length) return;
    future.push(currentSnapshot);
    const md = history.pop();
    applySnapshot(md);
  }

  function redo() {
    if (!future.length) return;
    history.push(currentSnapshot);
    const md = future.pop();
    applySnapshot(md);
  }

  function addRow(block) {
    block.rows = [...block.rows, block.header.map(() => "")];
    blocks = [...blocks];
    commit();
  }

  function addColumn(block) {
    block.header = [...block.header, ""];
    block.align = [...(block.align || []), "---"];
    block.rows = block.rows.map((r) => [...r, ""]);
    blocks = [...blocks];
    commit();
  }

  function caretAtEnd(el) {
    const sel = window.getSelection();
    if (!sel || !sel.rangeCount) return false;
    const range = sel.getRangeAt(0);
    if (!range.collapsed) return false;
    const probe = document.createRange();
    probe.selectNodeContents(el);
    probe.setStart(range.endContainer, range.endOffset);
    return probe.toString().length === 0;
  }

  function emit() {
    clearTimeout(timer);
    timer = setTimeout(commit, 300);
  }

  function onInput(event, block) {
    if (composing) return;
    record();
    block.text = htmlToInline(event.currentTarget.innerHTML);
    emit();
  }

  function onCompositionEnd(event, block) {
    composing = false;
    record();
    block.text = htmlToInline(event.currentTarget.innerHTML);
    emit();
  }

  function toggleTask(block) {
    block.checked = !block.checked;
    blocks = [...blocks];
    commit();
  }

  function rangeHtml(range) {
    const div = document.createElement("div");
    div.appendChild(range.cloneContents());
    return div.innerHTML;
  }

  function editableOf(node) {
    if (!node) return null;
    const el = node.nodeType === 1 ? node : node.parentElement;
    return el && el.closest ? el.closest(".editable") : null;
  }

  function crossBlockSelection() {
    const sel = window.getSelection();
    if (!sel || !sel.rangeCount) return null;
    const range = sel.getRangeAt(0);
    if (range.collapsed) return null;
    const startEd = editableOf(range.startContainer);
    const endEd = editableOf(range.endContainer);
    if (!startEd || !endEd || startEd === endEd) return null;
    if (!root.contains(startEd) || !root.contains(endEd)) return null;
    return { range, startEd, endEd };
  }

  function selectionCoversAll(range) {
    if (!allRange) return false;
    try {
      return (
        range.compareBoundaryPoints(Range.START_TO_START, allRange) <= 0 &&
        range.compareBoundaryPoints(Range.END_TO_END, allRange) >= 0
      );
    } catch {
      return false;
    }
  }

  function selectionCoversElement(range, el) {
    const whole = document.createRange();
    whole.selectNodeContents(el);
    try {
      return (
        range.compareBoundaryPoints(Range.START_TO_START, whole) <= 0 &&
        range.compareBoundaryPoints(Range.END_TO_END, whole) >= 0
      );
    } catch {
      return false;
    }
  }

  function replaceSelection(textToInsert) {
    const hit = crossBlockSelection();
    if (!hit) return false;
    const { range, startEd, endEd } = hit;
    const i = blocks.findIndex((b) => b.id === startEd.dataset.id);
    const j = blocks.findIndex((b) => b.id === endEd.dataset.id);
    if (i < 0 || j < 0 || j <= i) return false;
    const before = document.createRange();
    before.selectNodeContents(startEd);
    before.setEnd(range.startContainer, range.startOffset);
    const after = document.createRange();
    after.selectNodeContents(endEd);
    after.setStart(range.endContainer, range.endOffset);
    const text = htmlToInline(rangeHtml(before)) + textToInsert + htmlToInline(rangeHtml(after));
    const head = blocks[i];
    const texty = ["paragraph", "heading", "bullet", "ordered", "task", "quote"].includes(head.type);
    const merged = texty
      ? { ...head, text }
      : { id: head.id, type: "paragraph", text, depth: 0 };
    if (!text) Object.assign(merged, { type: "paragraph", depth: 0, checked: false });
    paint(startEd, merged.text);
    blocks = [...blocks.slice(0, i), merged, ...blocks.slice(j + 1)];
    commit();
    focusBlock(merged.id, "end");
    return true;
  }

  function blockMarkdown(block) {
    const pad = "  ".repeat(block.depth || 0);
    switch (block.type) {
      case "heading":
        return `${"#".repeat(block.level || 1)} ${block.text}`;
      case "bullet":
        return `${pad}- ${block.text}`;
      case "ordered":
        return `${pad}1. ${block.text}`;
      case "task":
        return `${pad}- [${block.checked ? "x" : " "}] ${block.text}`;
      case "quote":
        return `> ${block.text}`;
      case "code":
        return "```" + (block.lang || "") + "\n" + block.text + "\n```";
      case "hr":
        return "---";
      case "image":
        return `![${block.alt || ""}](${block.src || ""})`;
      case "table": {
        const row = (cells) => `| ${cells.join(" | ")} |`;
        const align = block.align && block.align.length ? block.align : block.header.map(() => "---");
        return [row(block.header), row(align), ...block.rows.map(row)].join("\n");
      }
      default:
        return block.text;
    }
  }

  function selectionMarkdown() {
    const hit = crossBlockSelection();
    if (!hit) return null;
    if (selectionCoversAll(hit.range)) return serialize(blocks).replace(/\n$/, "");
    const frag = hit.range.cloneContents();
    const out = [];
    let prevList = false;
    frag.childNodes.forEach((node) => {
      if (node.nodeType !== 1 || !node.classList || !node.classList.contains("next-block")) return;
      const block = blocks.find((b) => b.id === node.dataset.id);
      if (!block) return;
      const editable = node.querySelector(".editable");
      let value = block;
      if (editable) {
        value =
          block.type === "code"
            ? { ...block, text: editable.textContent }
            : { ...block, text: htmlToInline(editable.innerHTML) };
      }
      const isList = value.type === "bullet" || value.type === "ordered" || value.type === "task";
      if (out.length && !(isList && prevList)) out.push("");
      out.push(blockMarkdown(value));
      prevList = isList;
    });
    return out.join("\n");
  }

  function handleCopy(event) {
    if (source) return;
    const md = selectionMarkdown();
    if (md === null) return;
    event.preventDefault();
    event.clipboardData.setData("text/plain", md);
    event.clipboardData.setData("text/markdown", md);
  }

  function clearDocument() {
    blocks = [{ id: `n${nid++}`, type: "paragraph", text: "" }];
    allRange = null;
    commit();
    focusBlock(blocks[0].id, "end");
  }

  function handleCut(event) {
    if (source) return;
    const md = selectionMarkdown();
    if (md === null) return;
    event.preventDefault();
    event.clipboardData.setData("text/plain", md);
    event.clipboardData.setData("text/markdown", md);
    const sel = window.getSelection();
    if (sel && sel.rangeCount && selectionCoversAll(sel.getRangeAt(0))) clearDocument();
    else replaceSelection("");
  }

  function splitAtCaret(el) {
    const sel = window.getSelection();
    if (!sel || !sel.rangeCount) return ["", ""];
    const range = sel.getRangeAt(0);
    const before = document.createRange();
    before.selectNodeContents(el);
    before.setEnd(range.startContainer, range.startOffset);
    const after = document.createRange();
    after.selectNodeContents(el);
    after.setStart(range.endContainer, range.endOffset);
    return [htmlToInline(rangeHtml(before)), htmlToInline(rangeHtml(after))];
  }

  function caretAtStart(el) {
    const sel = window.getSelection();
    if (!sel || !sel.rangeCount) return false;
    const range = sel.getRangeAt(0);
    if (!range.collapsed) return false;
    const probe = document.createRange();
    probe.selectNodeContents(el);
    probe.setEnd(range.startContainer, range.startOffset);
    return probe.toString().length === 0;
  }

  async function focusBlock(id, where = "end") {
    await tick();
    const el = root && root.querySelector(`.editable[data-id="${id}"]`);
    if (!el) return;
    el.focus();
    const range = document.createRange();
    range.selectNodeContents(el);
    range.collapse(where === "start");
    const sel = window.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
  }

  export function focus() {
    const first = blocks[0];
    if (first) focusBlock(first.id, "start");
  }

  export function insert(text) {
    const cleaned = (text || "").trim();
    if (!cleaned) return;
    const added = parse(cleaned);
    const index = currentBlockIndex();
    blocks.splice(index + 1, 0, ...added);
    blocks = [...blocks];
    commit();
    focusBlock(added[added.length - 1].id, "end");
  }


  function imageSrc(src) {
    if (!src || /^(https?:|data:|\/)/.test(src)) return src;
    return `/files/${space}/${src}`;
  }

  function updateCell(block, kind, r, c, event) {
    const value = htmlToInline(event.currentTarget.innerHTML);
    if (kind === "h") block.header[c] = value;
    else block.rows[r][c] = value;
    emit();
  }

  function fileFromDataTransfer(dt) {
    if (!dt) return null;
    const items = dt.items ? Array.from(dt.items) : [];
    const item = items.find((i) => i.kind === "file");
    if (item) return item.getAsFile();
    const files = dt.files ? Array.from(dt.files) : [];
    return files[0] || null;
  }

  function currentBlockIndex() {
    const active = document.activeElement;
    if (!active) return blocks.length - 1;
    const host = active.closest ? active.closest(".next-block") : null;
    const el = host ? host.querySelector("[data-id]") : null;
    const id = el ? el.dataset.id : null;
    const index = blocks.findIndex((b) => b.id === id);
    return index >= 0 ? index : blocks.length - 1;
  }

  async function insertFile(file) {
    if (!file || !onUpload) return;
    const url = await onUpload(file);
    if (!url) return;
    const index = currentBlockIndex();
    const image = (file.type || "").startsWith("image/");
    const block = image
      ? {
          id: `n${nid++}`,
          type: "image",
          alt: file.name.replace(/\.[^.]+$/, ""),
          src: url,
        }
      : {
          id: `n${nid++}`,
          type: "paragraph",
          text: `[${file.name}](${url})`,
        };
    blocks.splice(index + 1, 0, block);
    blocks = [...blocks];
    commit();
    focusBlock(block.id, "end");
  }

  function handleClick(event) {
    const image = event.target.closest && event.target.closest(".next-image img");
    if (image) {
      event.preventDefault();
      if (onPreview) onPreview(image.getAttribute("src"));
      return;
    }
    const wiki = event.target.closest && event.target.closest(".wikilink");    if (wiki) {
      event.preventDefault();
      if (onWiki) onWiki(wiki.dataset.wiki || wiki.textContent);
      return;
    }
    const link = event.target.closest && event.target.closest("a[href]");
    if (!link) return;
    const href = link.getAttribute("href");
    if (!href) return;
    event.preventDefault();
    if (href.startsWith("#")) {
      location.hash = href;
    } else if (/^https?:/i.test(href)) {
      window.open(href, "_blank", "noopener");
    }
  }

  async function handlePaste(event) {
    if (source) return;
    const file = fileFromDataTransfer(event.clipboardData);
    if (file) {
      event.preventDefault();
      await insertFile(file);
      return;
    }
    const text = event.clipboardData && event.clipboardData.getData("text/plain");
    if (text && crossBlockSelection()) {
      event.preventDefault();
      const sel = window.getSelection();
      if (sel && sel.rangeCount && selectionCoversAll(sel.getRangeAt(0))) {
        blocks = parse(text);
        allRange = null;
        commit();
        focusBlock(blocks[0] && blocks[0].id, "end");
      } else {
        replaceSelection(text.replace(/\s*\n\s*/g, " "));
      }
    }
  }

  async function handleDrop(event) {
    if (source) return;
    const file = fileFromDataTransfer(event.dataTransfer);
    if (!file) return;
    event.preventDefault();
    await insertFile(file);
  }

  function deleteRow(block) {
    if (!activeCell || activeCell.blockId !== block.id || activeCell.kind !== "r") return;
    block.rows.splice(activeCell.r, 1);
    activeCell = null;
    blocks = [...blocks];
    commit();
  }

  function deleteColumn(block) {
    if (!activeCell || activeCell.blockId !== block.id) return;
    const c = activeCell.c;
    block.header.splice(c, 1);
    block.align.splice(c, 1);
    block.rows.forEach((r) => r.splice(c, 1));
    activeCell = null;
    blocks = [...blocks];
    commit();
  }

  function orderedNumber(index) {
    const depth = blocks[index].depth || 0;
    let n = 1;
    for (let k = index - 1; k >= 0; k--) {
      const b = blocks[k];
      if (b.type !== "ordered" || (b.depth || 0) !== depth) break;
      n++;
    }
    return n;
  }

  async function onCellKeydown(event, block, cell) {
    if (event.key === "Enter") {
      event.preventDefault();
      const row = cell.parentElement;
      const col = Array.from(row.children).indexOf(cell);
      const next = row.nextElementSibling;
      if (next && next.children[col]) next.children[col].focus();
      else if (cell.tagName === "TH") {
        const body = cell.closest("table").querySelector("tbody tr");
        if (body && body.children[col]) body.children[col].focus();
      }
      return;
    }
    if (event.key !== "Tab") return;
    event.preventDefault();
    const table = cell.closest("table");
    const cells = Array.from(table.querySelectorAll("th, td"));
    const index = cells.indexOf(cell);
    if (event.shiftKey) {
      if (index > 0) cells[index - 1].focus();
      return;
    }
    if (index < cells.length - 1) {
      cells[index + 1].focus();
      return;
    }
    addRow(block);
    await tick();
    const rows = table.querySelectorAll("tbody tr");
    const lastRow = rows[rows.length - 1];
    if (lastRow && lastRow.children[0]) lastRow.children[0].focus();
  }

  function onRootKeydown(event) {
    if (source) return;
    const active = document.activeElement;
    const inCell = active && active.closest && active.closest(".next-table");
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "a") {
      if (inCell) return;
      event.preventDefault();
      const sel = window.getSelection();
      const current = sel && sel.rangeCount ? editableOf(sel.anchorNode) : null;
      if (current && !selectionCoversElement(sel.getRangeAt(0), current)) {
        const body = document.createRange();
        body.selectNodeContents(current);
        sel.removeAllRanges();
        sel.addRange(body);
        allRange = null;
        return;
      }
      const els = Array.from(root.querySelectorAll(".editable"));
      if (!els.length) return;
      const range = document.createRange();
      range.setStart(els[0], 0);
      const last = els[els.length - 1];
      range.setEnd(last, last.childNodes.length);
      sel.removeAllRanges();
      sel.addRange(range);
      allRange = range.cloneRange();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z") {
      event.preventDefault();
      if (event.shiftKey) redo();
      else undo();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "y") {
      event.preventDefault();
      redo();
      return;
    }
    if (crossBlockSelection() && !event.ctrlKey && !event.metaKey && !event.altKey && !event.isComposing) {
      if (event.key.length === 1) {
        event.preventDefault();
        replaceSelection(event.key);
        return;
      }
      if (event.key === "Backspace" || event.key === "Delete" || event.key === "Enter") {
        event.preventDefault();
        replaceSelection("");
        return;
      }
    }
  }

  function syncText(el, value) {
    const apply = (text) => {
      const next = text || "";
      // Only touch the DOM when it drifted from the model: rewriting the text
      // node on every keystroke would collapse the caret.
      if (el.innerText !== next) el.textContent = next;
    };
    apply(value);
    return { update: apply };
  }

  function paint(el, text) {
    if (!el) return;
    const html = inlineToHtml(text);
    if (el.innerHTML !== html) el.innerHTML = html;
  }

  function onKeydown(event, block, index) {
    const el = event.currentTarget;

    if (event.key === "Tab" && block.type === "code") {
      event.preventDefault();
      const sel = window.getSelection();
      if (!sel || !sel.rangeCount) return;
      const range = sel.getRangeAt(0);
      if (!el.contains(range.startContainer)) return;
      const probe = document.createRange();
      probe.selectNodeContents(el);
      probe.setEnd(range.startContainer, range.startOffset);
      const at = probe.toString().length;
      range.deleteContents();
      range.insertNode(document.createTextNode("  "));
      el.normalize();
      block.text = el.innerText;
      const text = el.firstChild;
      if (text) {
        const caret = document.createRange();
        caret.setStart(text, at + 2);
        caret.collapse(true);
        sel.removeAllRanges();
        sel.addRange(caret);
      }
      emit();
      return;
    }

    if (event.key === "Tab" && (block.type === "bullet" || block.type === "ordered" || block.type === "task")) {
      event.preventDefault();
      block.depth = Math.max(0, (block.depth || 0) + (event.shiftKey ? -1 : 1));
      blocks = [...blocks];
      commit();
      focusBlock(block.id, "end");
      return;
    }
    if (event.key === "ArrowUp" && caretAtStart(el) && index > 0) {
      const prev = blocks[index - 1];
      if (prev.type !== "hr" && prev.type !== "table" && prev.type !== "image" && prev.type !== "frontmatter") {
        event.preventDefault();
        focusBlock(prev.id, "end");
        return;
      }
    }
    if (event.key === "ArrowDown" && caretAtEnd(el) && index < blocks.length - 1) {
      const next = blocks[index + 1];
      if (next.type !== "hr" && next.type !== "table" && next.type !== "image" && next.type !== "frontmatter") {
        event.preventDefault();
        focusBlock(next.id, "start");
        return;
      }
    }

    if ((event.metaKey || event.ctrlKey) && !event.shiftKey && /^[bi]$/i.test(event.key) && block.type !== "code") {
      event.preventDefault();
      document.execCommand(event.key.toLowerCase() === "b" ? "bold" : "italic");
      block.text = htmlToInline(el.innerHTML);
      emit();
      return;
    }

    if (event.key === " " && !event.shiftKey && block.type !== "code") {
      const current = htmlToInline(el.innerHTML);
      const taskMatch = /^(?:[-*+]\s*)?\[([ xX])\]$/.exec(current);
      if (taskMatch) {
        event.preventDefault();
        block.type = "task";
        block.checked = taskMatch[1].toLowerCase() === "x";
        block.text = "";
        paint(el, "");
        blocks = [...blocks];
        commit();
        focusBlock(block.id, "start");
        return;
      }
    }

    if (event.key === " " && !event.shiftKey && block.type !== "code") {
      const text = htmlToInline(el.innerHTML);
      const m = /^(#{1,6}|-|\*|>|1\.|```)$/.exec(text);
      if (m) {
        event.preventDefault();
        const token = m[1];
        if (token.startsWith("#")) {
          block.type = "heading";
          block.level = token.length;
        } else if (token === "```") {
          block.type = "code";
          block.lang = "";
        } else if (token === ">" ) {
          block.type = "quote";
        } else if (token === "1.") {
          block.type = "ordered";
        } else {
          block.type = "bullet";
        }
        block.text = "";
        paint(el, "");
        blocks = [...blocks];
        commit();
        focusBlock(block.id, "start");
        return;
      }
    }
    if (event.key === "Enter" && !event.shiftKey && block.type !== "code") {
      event.preventDefault();
      const listy = block.type === "bullet" || block.type === "ordered" || block.type === "task";
      if (listy && !block.text.trim()) {
        if (blocks.length > 1) {
          blocks = [...blocks.slice(0, index), ...blocks.slice(index + 1)];
          commit();
          focusBlock(blocks[Math.max(0, index - 1)].id, "end");
        } else {
          block.type = "paragraph";
          block.depth = 0;
          blocks = [...blocks];
          commit();
          focusBlock(block.id, "start");
        }
        return;
      }
      const [before, after] = splitAtCaret(el);
      block.text = before;
      paint(el, before);
      const next = {
        id: `n${nid++}`,
        type: block.type === "bullet" || block.type === "ordered" || block.type === "task" ? block.type : "paragraph",
        text: after,
        depth: block.depth || 0,
        checked: false,
      };
      blocks.splice(index + 1, 0, next);
      blocks = [...blocks];
      commit();
      focusBlock(next.id, "start");
      return;
    }

    if (event.key === "Enter" && event.shiftKey && block.type !== "code") {
      event.preventDefault();
      const [before, after] = splitAtCaret(el);
      block.text = before;
      paint(el, before);
      const next = {
        id: `n${nid++}`,
        type: block.type === "bullet" || block.type === "ordered" || block.type === "task" ? block.type : "paragraph",
        text: after,
        depth: block.depth || 0,
        checked: false,
      };
      blocks.splice(index + 1, 0, next);
      blocks = [...blocks];
      commit();
      focusBlock(next.id, "start");
      return;
    }

    if (event.key === "Backspace" && caretAtStart(el) && index > 0) {
      const prev = blocks[index - 1];
      if (prev.type === "code" || prev.type === "hr" || prev.type === "frontmatter") return;
      event.preventDefault();
      prev.text = prev.text ? `${prev.text}${block.text}` : block.text;
      const prevEl = root.querySelector(`.editable[data-id="${prev.id}"]`);
      paint(prevEl, prev.text);
      blocks.splice(index, 1);
      blocks = [...blocks];
      commit();
      focusBlock(prev.id, "end");
    }
  }

  afterUpdate(() => {
    if (source) return;
    if (expected !== null) {
      if (value === expected) expected = null;
      return;
    }
    if (value !== lastEmitted && value !== serialize(blocks)) {
      blocks = parse(value);
      lastEmitted = value;
      currentSnapshot = value;
      history = [];
      future = [];
    }
  });
</script>

<div class="next-editor" bind:this={root} on:keydown={onRootKeydown} on:click={handleClick} on:paste={handlePaste} on:copy={handleCopy} on:cut={handleCut} on:drop={handleDrop} on:dragover|preventDefault>
  {#if source}
    <textarea
      class="next-source"
      value={value}
      spellcheck="false"
      on:input={(e) => onChange(e.currentTarget.value)}
    ></textarea>
  {:else}
    <div class="next-inner">
      {#each blocks as block, i (block.id)}
        <div
          class="next-block"
          data-type={block.type}
          data-id={block.id}
          data-depth={block.depth || 0}
          data-level={block.level || ""}
          style={`margin-left:${(block.depth || 0) * 22}px`}
        >
          {#if block.type === "frontmatter"}
            <details class="next-frontmatter">
              <summary>Properties</summary>
              <pre>{block.text}</pre>
            </details>
          {:else if block.type === "hr"}
            <hr class="next-hr" />
          {:else if block.type === "table"}
            <div class="next-table-block">
              <div class="next-table-tools">
                <button type="button" on:click={() => addRow(block)}>+ row</button>
                <button type="button" on:click={() => addColumn(block)}>+ col</button>
                <button type="button" on:click={() => deleteRow(block)}>- row</button>
                <button type="button" on:click={() => deleteColumn(block)}>- col</button>
              </div>
              <div class="next-table-wrap">
              <table class="next-table">
                <thead>
                  <tr>
                    {#each block.header as cell, c}
                      <th
                        contenteditable="true"
                        role="textbox" tabindex="-1"
                        on:focus={() => (activeCell = { blockId: block.id, kind: "h", r: 0, c })}
                        on:input={(e) => updateCell(block, "h", 0, c, e)}
                        on:keydown={(e) => onCellKeydown(e, block, e.currentTarget)}
                      >{@html inlineToHtml(cell)}</th>
                    {/each}
                  </tr>
                </thead>
                <tbody>
                  {#each block.rows as row, r}
                    <tr>
                      {#each row as cell, c}
                        <td
                          contenteditable="true"
                          role="textbox" tabindex="-1"
                          on:focus={() => (activeCell = { blockId: block.id, kind: "r", r, c })}
                          on:input={(e) => updateCell(block, "r", r, c, e)}
                          on:keydown={(e) => onCellKeydown(e, block, e.currentTarget)}
                        >{@html inlineToHtml(cell)}</td>
                      {/each}
                    </tr>
                  {/each}
                </tbody>
                </table>
              </div>
            </div>
          {:else if block.type === "image"}
            <figure class="next-image">
              <img src={imageSrc(block.src)} alt={block.alt || ""} loading="lazy" />
              <figcaption
                contenteditable="true"
                role="textbox" tabindex="-1"
                use:syncText={block.alt || ""}
                on:input={(e) => { block.alt = htmlToInline(e.currentTarget.innerHTML); emit(); }}
              ></figcaption>
            </figure>
          {:else}
            {#if block.type === "bullet"}
              <span class="next-marker bullet"></span>
            {:else if block.type === "ordered"}
              <span class="next-marker">{orderedNumber(i)}.</span>
            {:else if block.type === "task"}
              <button
                class="next-task"
                class:checked={block.checked}
                aria-label={block.checked ? "done" : "todo"}
                on:click|preventDefault={() => toggleTask(block)}
              ></button>
            {/if}
            {#if block.type === "code"}
              <pre
                class="editable next-code"
                contenteditable="true"
                role="textbox" tabindex="-1"
                aria-multiline="true"
                data-id={block.id}
                use:syncText={block.text}
                on:input={(e) => {
                  block.text = e.currentTarget.innerText;
                  emit();
                }}
                on:keydown={(e) => onKeydown(e, block, i)}
              ></pre>
            {:else}
              <div
                class="editable"
                class:task-done={block.type === "task" && block.checked}
                contenteditable="true"
                role="textbox" tabindex="-1"
                aria-multiline="true"
                data-id={block.id}
                on:input={(e) => onInput(e, block)}
                on:keydown={(e) => onKeydown(e, block, i)}
                on:compositionstart={() => (composing = true)}
                on:compositionend={(e) => onCompositionEnd(e, block)}
              >{@html inlineToHtml(block.text)}</div>
            {/if}
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .next-editor { flex: 1; min-height: 0; overflow: auto; }
  .next-inner { max-width: 840px; margin: 0 auto; padding: 36px 0 42vh; }
  .next-block {
    display: flex; align-items: flex-start; gap: 8px;
    padding: 3px var(--editor-pad); scroll-margin: 80px;
  }
  .next-block[data-type="heading"] { margin-top: 0.85em; }
  .next-block:first-child { margin-top: 0; }
  .next-block[data-type="bullet"],
  .next-block[data-type="ordered"],
  .next-block[data-type="task"] { margin-top: 0.12em; }
  .editable {
    flex: 1; min-height: 1.8em; outline: none;
    font-size: 16px; line-height: 1.8; white-space: pre-wrap; word-break: break-word;
  }
  .next-block[data-type="heading"] .editable { font-size: 2em; font-weight: 650; letter-spacing: -0.03em; line-height: 1.25; }
  .next-block[data-type="heading"][data-level="2"] .editable { font-size: 1.5em; }
  .next-block[data-type="heading"][data-level="3"] .editable { font-size: 1.22em; }
  .next-block[data-type="heading"][data-level="4"] .editable,
  .next-block[data-type="heading"][data-level="5"] .editable,
  .next-block[data-type="heading"][data-level="6"] .editable { font-size: 1.05em; }
  .next-marker {
    flex: 0 0 auto; min-width: 22px; color: var(--muted); font-size: 15px; line-height: 1.9;
    text-align: right; user-select: none; font-variant-numeric: tabular-nums;
  }
  .next-marker.bullet { width: 6px; min-width: 6px; height: 6px; border-radius: 50%; background: var(--muted); margin: 11px 12px 0 4px; }
  .next-block[data-depth="1"] > .next-marker.bullet { background: transparent; box-shadow: inset 0 0 0 1.5px var(--muted); }
  .next-block[data-depth="2"] > .next-marker.bullet { border-radius: 1px; }
  .next-task {
    flex: 0 0 auto; width: 16px; height: 16px; margin: 8px 6px 0 0; padding: 0;
    border: 1.5px solid var(--muted); border-radius: 4px; background: transparent; position: relative;
  }
  .next-task.checked { background: var(--accent); border-color: var(--accent); }
  .next-task.checked::after {
    content: ""; position: absolute; left: 4px; top: 1px; width: 4px; height: 8px;
    border: solid var(--bg); border-width: 0 2px 2px 0; transform: rotate(45deg);
  }
  .next-block[data-type="quote"] .editable { color: var(--muted); border-left: 2px solid var(--border); padding-left: 14px; }
  .next-frontmatter {
    flex: 1; border: 1px solid var(--border); border-radius: 9px;
    background: var(--panel-2); padding: 7px 12px 9px;
  }
  .next-frontmatter summary {
    cursor: pointer; color: var(--muted); font-size: 11px;
    letter-spacing: 0.05em; text-transform: uppercase;
  }
  .next-frontmatter pre {
    margin: 8px 0 2px; font-family: var(--mono); font-size: 12px; line-height: 1.6;
    white-space: pre-wrap; color: var(--muted);
  }
  .editable.task-done { color: var(--muted); text-decoration: line-through; text-decoration-color: var(--border); }
  .next-code {
    margin: 6px 0; padding: 14px 16px; background: var(--code-bg);
    border: 1px solid var(--border); border-radius: 9px;
    font-family: var(--mono); font-size: 13.5px; line-height: 1.65;
    white-space: pre; overflow: auto;
  }
  .next-table-block { flex: 1; min-width: 0; }
  .next-table-tools { display: flex; gap: 6px; margin: 2px 0 6px; }
  .next-table-tools button {
    height: 24px; padding: 0 8px; border: 1px solid var(--border); border-radius: 6px;
    background: var(--panel); color: var(--muted); font-size: 11px;
  }
  .next-table-tools button:hover { background: var(--hover); color: var(--text); }
  .next-table-wrap { overflow: auto; }
  .next-table { border-collapse: collapse; width: 100%; font-size: 14px; line-height: 1.5; }
  .next-table th, .next-table td {
    border: 1px solid var(--border); padding: 8px 12px; min-width: 80px;
    text-align: left; vertical-align: top;
  }
  .next-table th { background: var(--panel-2); font-weight: 600; }
  .next-table [contenteditable] { outline: none; }
  .next-image { flex: 1; margin: 8px 0; }
  .next-image img { max-width: 100%; max-height: 520px; width: auto; height: auto; border-radius: 8px; display: block; }
  .next-image figcaption {
    margin-top: 6px; color: var(--muted); font-size: 13px; outline: none;
  }
  .next-hr { flex: 1; border: 0; border-top: 1px solid var(--border); margin: 20px 0; }
  .next-source {
    width: 100%; height: 100%; border: 0; outline: none; resize: none;
    background: transparent; color: var(--text); padding: 36px max(22px, 5vw);
    font-family: var(--mono); font-size: 14.5px; line-height: 1.7;
  }
  :global(.next-editor a) { color: var(--accent); text-decoration: underline; }
  :global(.next-editor .wikilink) { color: var(--accent); }
  :global(.next-editor code) {
    font-family: var(--mono); font-size: 0.88em; background: var(--code-bg);
    padding: 0.12em 0.34em; border-radius: 4px;
  }
</style>
