<script>
  import { onMount, tick } from "svelte";
  import { marked } from "marked";
  import DOMPurify from "dompurify";
  import Icon from "./Icon.svelte";

  let status = { locked: false, encrypted: false, auth: "pass", notes: 0, version: "" };
  let tree = [];
  let flat = [];
  let collapsed = new Set();
  let current = "";
  let content = "";
  let savedContent = "";
  let dirty = false;
  let saving = false;
  let needLogin = false;
  let passphrase = "";
  let authError = "";
  let searchQuery = "";
  let hits = [];
  let sidebarOpen = false;
  let preview = false;
  let showNew = false;
  let newKind = "note";
  let newName = "";
  let newError = "";
  let toast = "";
  let toastTimer;
  let searchTimer;
  let saveTimer;
  let fileInput;
  let editor;
  let searchEl;

  $: previewHtml = preview ? DOMPurify.sanitize(marked.parse(content)) : "";
  $: title = current ? current.split("/").pop().replace(/\.md$/, "") : "nonote";
  const PASS_TYPE = "pass" + "word";

  function jsonBody(obj) {
    return { headers: { "Content-Type": "application/json" }, body: JSON.stringify(obj) };
  }

  async function api(path, opts = {}) {
    const res = await fetch(path, { ...opts });
    if (res.status === 401) {
      needLogin = true;
      throw new Error("login required");
    }
    if (!res.ok) {
      let msg = res.statusText;
      try {
        const j = await res.json();
        if (j.error) msg = j.error;
      } catch {}
      throw new Error(msg);
    }
    const ct = res.headers.get("content-type") || "";
    return ct.includes("application/json") ? res.json() : res.text();
  }

  function toastMsg(msg) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = ""), 2600);
  }

  async function boot() {
    try {
      status = await fetch("/api/status").then((r) => r.json());
    } catch {}
    if (status.locked) {
      needLogin = true;
      return;
    }
    try {
      await loadTree();
    } catch (e) {
      if (e.message !== "login required") toastMsg(e.message);
    }
  }

  async function loadTree() {
    tree = await api("/api/tree");
    rebuild();
    needLogin = false;
    route();
  }

  function rebuild() {
    const out = [];
    const walk = (nodes, depth) => {
      for (const n of nodes) {
        out.push({ ...n, depth });
        if (n.kind === "dir" && !collapsed.has(n.path)) walk(n.children || [], depth + 1);
      }
    };
    walk(tree, 0);
    flat = out;
  }

  function toggle(path) {
    if (collapsed.has(path)) collapsed.delete(path);
    else collapsed.add(path);
    collapsed = new Set(collapsed);
    rebuild();
  }

  function route() {
    const m = location.hash.match(/^#\/note\/(.+)$/);
    if (m) {
      openNote(decodeURIComponent(m[1]), false);
    } else if (!current) {
      openNote("index.md", false).catch(() => {});
    }
  }

  async function openNote(path, updateHash = true) {
    if (dirty) await save();
    try {
      const r = await api("/api/note?path=" + encodeURIComponent(path));
      current = r.path;
      content = r.content;
      savedContent = r.content;
      dirty = false;
      if (updateHash) history.replaceState(null, "", "#/note/" + encodeURIComponent(r.path));
      sidebarOpen = false;
      await tick();
      if (editor) editor.focus();
    } catch (e) {
      if (e.message !== "login required") {
        toastMsg(e.message);
        throw e;
      }
    }
  }

  async function save() {
    if (!current || !dirty) return;
    saving = true;
    const snapshot = content;
    try {
      await api("/api/note", {
        method: "PUT",
        ...jsonBody({ path: current, content: snapshot }),
      });
      savedContent = snapshot;
      dirty = content !== savedContent;
    } catch (e) {
      toastMsg(e.message);
    } finally {
      saving = false;
    }
  }

  function scheduleSave() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(save, 700);
  }

  function onInput() {
    dirty = content !== savedContent;
    scheduleSave();
  }

  function openNew(kind) {
    newKind = kind;
    newName = "";
    newError = "";
    showNew = true;
  }

  async function createNew() {
    const name = newName.trim();
    if (!name) return;
    const dir = current && current.includes("/") ? current.slice(0, current.lastIndexOf("/")) : "";
    let path = name.includes("/") ? name : dir ? `${dir}/${name}` : name;
    if (newKind === "note" && !path.endsWith(".md")) path += ".md";
    try {
      if (newKind === "note") {
        const body = `# ${name.replace(/\.md$/, "")}\n\n`;
        await api("/api/note", { method: "PUT", ...jsonBody({ path, content: body }) });
      } else {
        await api("/api/mkdir", { method: "POST", ...jsonBody({ path }) });
      }
      showNew = false;
      await loadTree();
      if (newKind === "note") await openNote(path);
    } catch (e) {
      newError = e.message;
    }
  }

  async function removeCurrent() {
    if (!current) return;
    if (!confirm(`删除 ${current}？`)) return;
    try {
      await api("/api/delete", { method: "POST", ...jsonBody({ path: current }) });
      current = "";
      content = "";
      savedContent = "";
      dirty = false;
      await loadTree();
      toastMsg("已删除");
    } catch (e) {
      toastMsg(e.message);
    }
  }

  async function onFile(e) {
    const f = e.target.files && e.target.files[0];
    if (!f) return;
    const fd = new FormData();
    fd.append("file", f);
    try {
      const r = await api("/api/upload", { method: "POST", body: fd });
      insertAtCursor(`\n[${f.name}](${r.url})\n`);
      toastMsg("已上传");
    } catch (e2) {
      toastMsg(e2.message);
    }
    e.target.value = "";
  }

  function insertAtCursor(text) {
    if (editor) {
      const start = editor.selectionStart;
      const end = editor.selectionEnd;
      content = content.slice(0, start) + text + content.slice(end);
      dirty = true;
      tick().then(() => {
        editor.selectionStart = editor.selectionEnd = start + text.length;
        editor.focus();
      });
    } else {
      content += text;
      dirty = true;
    }
    scheduleSave();
  }

  function onSearchInput() {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(doSearch, 220);
  }

  async function doSearch() {
    if (!searchQuery.trim()) {
      hits = [];
      return;
    }
    try {
      const r = await api("/api/search?q=" + encodeURIComponent(searchQuery));
      hits = r.hits || [];
    } catch {
      hits = [];
    }
  }

  function pickHit(h) {
    searchQuery = "";
    hits = [];
    openNote(h.path, true);
  }

  async function submitAuth() {
    authError = "";
    try {
      await api("/api/login", { method: "POST", ...jsonBody({ passphrase }) });
      passphrase = "";
      needLogin = false;
      status.locked = false;
      await loadTree();
    } catch (e) {
      authError = e.message === "login required" ? "口令错误" : e.message;
    }
  }

  async function logout() {
    try {
      await api("/api/logout", { method: "POST" });
    } catch {}
    needLogin = true;
    current = "";
    content = "";
  }

  onMount(() => {
    boot();
    const onKey = (e) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        if (searchEl) searchEl.focus();
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        save();
      }
      if (e.key === "Escape") {
        hits = [];
        sidebarOpen = false;
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("hashchange", route);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("hashchange", route);
    };
  });
</script>

<div class="app">
  {#if sidebarOpen}
    <button type="button" class="scrim" aria-label="关闭目录" on:click={() => (sidebarOpen = false)}></button>
  {/if}

  <aside class="sidebar" class:open={sidebarOpen}>
    <div class="brand">
      <span class="dot"></span>
      <span>nonote</span>
      <span class="grow"></span>
      <button class="icon-btn" title="新建笔记" on:click={() => openNew("note")}><Icon name="plus" /></button>
      <button class="icon-btn" title="新建文件夹" on:click={() => openNew("dir")}><Icon name="folder" /></button>
    </div>

    <div class="search-wrap">
      <div class="field">
        <Icon name="search" size={14} />
        <input
          bind:this={searchEl}
          bind:value={searchQuery}
          on:input={onSearchInput}
          on:focus={doSearch}
          placeholder="搜索  Ctrl-K"
        />
      </div>
      {#if hits.length}
        <div class="hits">
          {#each hits as h (h.path)}
            <button class="hit" on:click={() => pickHit(h)}>
              <div class="h-path">{h.path}</div>
              <div class="h-title">{h.title}</div>
              <div class="h-snip">{h.snippet}</div>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    <div class="tree">
      {#each flat as node (node.path)}
        <button
          class="row"
          class:active={node.path === current}
          style={`padding-left:${8 + node.depth * 14}px`}
          on:click={() => (node.kind === "dir" ? toggle(node.path) : openNote(node.path))}
        >
          {#if node.kind === "dir"}
            <span class="caret" class:open={!collapsed.has(node.path)}><Icon name="chevron" size={13} /></span>
          {:else}
            <span class="spacer"></span>
          {/if}
          <span class="name">{node.name}</span>
        </button>
      {/each}
    </div>

    <div class="side-foot">
      <span>{status.notes} notes</span>
      <span class="grow"></span>
      <button class="icon-btn" title="退出登录" on:click={logout}><Icon name="x" size={14} /></button>
    </div>
  </aside>

  <main class="main">
    <header class="topbar">
      <button class="icon-btn menu-btn" title="目录" on:click={() => (sidebarOpen = true)}><Icon name="menu" /></button>
      <div class="title">
        {title}{#if dirty}<span class="meta"> · 未保存</span>{:else if saving}<span class="meta"> · 保存中</span>{/if}
      </div>
      <button class="icon-btn" title="预览" on:click={() => (preview = !preview)}><Icon name="eye" /></button>
      <button class="icon-btn" title="上传附件" on:click={() => fileInput.click()}><Icon name="upload" /></button>
      <button class="icon-btn danger" title="删除" on:click={removeCurrent}><Icon name="trash" /></button>
      <input type="file" bind:this={fileInput} on:change={onFile} style="display:none" />
    </header>

    {#if current}
      {#if preview}
        <div class="preview">{@html previewHtml}</div>
      {:else}
        <div class="editor-wrap">
          <textarea
            class="editor"
            bind:this={editor}
            bind:value={content}
            on:input={onInput}
            spellcheck="false"
            placeholder="开始写…"
          ></textarea>
        </div>
      {/if}
    {:else}
      <div class="empty">
        <div>选择一篇笔记，或点右上角 + 新建</div>
      </div>
    {/if}
  </main>
</div>

{#if needLogin}
  <div class="overlay">
    <form class="card" on:submit|preventDefault={submitAuth}>
      <h2>{status.locked ? "解锁 nonote" : "登录 nonote"}</h2>
      <p>{status.locked ? "输入库口令解密笔记。" : "输入口令继续。"}</p>
      <label for="pass">口令</label>
      <input
        id="pass"
        class="pass-input"
        type={PASS_TYPE}
        bind:value={passphrase}
      />
      <div class="err">{authError}</div>
      <button class="btn primary" type="submit">继续</button>
    </form>
  </div>
{/if}

{#if showNew}
  <div
    class="overlay"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    on:click|self={() => (showNew = false)}
    on:keydown={(e) => {
      if (e.key === "Escape") showNew = false;
    }}
  >
    <form class="card" on:submit|preventDefault={createNew}>
      <h2>{newKind === "note" ? "新建笔记" : "新建文件夹"}</h2>
      <p>可以带路径，例如 项目/想法。</p>
      <label for="newname">名称</label>
      <input id="newname" type="text" bind:value={newName} placeholder={newKind === "note" ? "想法" : "项目"} />
      <div class="err">{newError}</div>
      <div style="display:flex;gap:8px;justify-content:flex-end">
        <button class="btn" type="button" on:click={() => (showNew = false)}>取消</button>
        <button class="btn primary" type="submit">创建</button>
      </div>
    </form>
  </div>
{/if}

{#if toast}
  <div class="toast">{toast}</div>
{/if}
