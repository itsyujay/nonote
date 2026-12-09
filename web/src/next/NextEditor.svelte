<script>
  import { afterUpdate, tick } from "svelte";
  import { parse, serialize, inlineToHtml, htmlToInline } from "./parser.js";

  export let value = "";
  export let onChange = () => {};
  export let source = false;
  export let space = "";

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

  function onRootKeydown(event) {
    if (source) return;
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "z") {
      event.preventDefault();
      if (event.shiftKey) redo();
      else undo();
    } else if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "y") {
      event.preventDefault();
      redo();
    }
  }

  function onKeydown(event, block, index) {
    const el = event.currentTarget;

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
      if (prev.type !== "hr" && prev.type !== "table" && prev.type !== "image") {
        event.preventDefault();
        focusBlock(prev.id, "end");
        return;
      }
    }
    if (event.key === "ArrowDown" && caretAtEnd(el) && index < blocks.length - 1) {
      const next = blocks[index + 1];
      if (next.type !== "hr" && next.type !== "table" && next.type !== "image") {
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
      const taskMatch = /^[-*+]\s*\[([ xX])\]$/.exec(current);
      if (taskMatch) {
        event.preventDefault();
        block.type = "task";
        block.checked = taskMatch[1].toLowerCase() === "x";
        block.text = "";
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
        blocks = [...blocks];
        commit();
        focusBlock(block.id, "start");
        return;
      }
    }

    if (event.key === "Enter" && !event.shiftKey && block.type !== "code") {
      event.preventDefault();
      const [before, after] = splitAtCaret(el);
      block.text = before;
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
      if (prev.type === "code" || prev.type === "hr") return;
      event.preventDefault();
      prev.text = prev.text ? `${prev.text}\n${block.text}` : block.text;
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

<div class="next-editor" bind:this={root} on:keydown={onRootKeydown}>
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
          data-level={block.level || ""}
          style={`margin-left:${(block.depth || 0) * 18}px`}
        >
          {#if block.type === "hr"}
            <hr class="next-hr" />
          {:else if block.type === "table"}
            <div class="next-table-block">
              <div class="next-table-tools">
                <button type="button" on:click={() => addRow(block)}>+ row</button>
                <button type="button" on:click={() => addColumn(block)}>+ col</button>
              </div>
              <div class="next-table-wrap">
              <table class="next-table">
                <thead>
                  <tr>
                    {#each block.header as cell, c}
                      <th
                        contenteditable="true"
                        role="textbox" tabindex="-1"
                        on:input={(e) => updateCell(block, "h", 0, c, e)}
                        on:keydown={(e) => { if (e.key === "Enter") e.preventDefault(); }}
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
                          on:input={(e) => updateCell(block, "r", r, c, e)}
                          on:keydown={(e) => { if (e.key === "Enter") e.preventDefault(); }}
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
                on:input={(e) => { block.alt = htmlToInline(e.currentTarget.innerHTML); emit(); }}
              >{block.alt || ""}</figcaption>
            </figure>
          {:else}
            {#if block.type === "bullet"}
              <span class="next-marker bullet"></span>
            {:else if block.type === "ordered"}
              <span class="next-marker">1.</span>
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
                on:input={(e) => {
                  block.text = e.currentTarget.innerText;
                  emit();
                }}
                on:keydown={(e) => onKeydown(e, block, i)}
              >{block.text}</pre>
            {:else}
              <div
                class="editable"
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
    flex: 0 0 auto; width: 18px; color: var(--muted); font-size: 15px; line-height: 1.9;
    text-align: right; user-select: none;
  }
  .next-marker.bullet { width: 6px; height: 6px; border-radius: 50%; background: var(--muted); margin: 11px 12px 0 3px; }
  .next-task {
    flex: 0 0 auto; width: 15px; height: 15px; margin: 8px 3px 0 0; padding: 0;
    border: 1.5px solid var(--muted); border-radius: 4px; background: transparent; position: relative;
  }
  .next-task.checked { background: var(--accent); border-color: var(--accent); }
  .next-task.checked::after {
    content: ""; position: absolute; left: 4px; top: 1px; width: 4px; height: 8px;
    border: solid var(--bg); border-width: 0 2px 2px 0; transform: rotate(45deg);
  }
  .next-block[data-type="quote"] .editable { color: var(--muted); border-left: 2px solid var(--border); padding-left: 14px; }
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
