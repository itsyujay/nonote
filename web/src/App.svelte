<script>
  import { onMount, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import Mark from "./Mark.svelte";

  let status = { locked: false, encrypted: false, auth: "pass", notes: 0, version: "", spaces: [], default_note: null };
  let spaces = [];
  let activeSpace = "";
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
  let showNew = false;
  let newKind = "note";
  let newName = "";
  let newError = "";
  let toast = "";
  let toastTimer;
  let searchTimer;
  let saveTimer;
  let theme = "system";
  let sourceMode = false;
  let fileInput;
  let editorRef;
  let editorComp = null;
  let editorPromise = null;
  let searchEl;

  $: themeIcon = theme === "dark" ? "moon" : theme === "light" ? "sun" : "monitor";
  $: themeLabel = theme === "dark" ? "深色" : theme === "light" ? "浅色" : "跟随系统";

  function applyTheme() {
    if (theme === "system") document.documentElement.removeAttribute("data-theme");
    else document.documentElement.setAttribute("data-theme", theme);
    localStorage.setItem("nonote.theme", theme);
  }

  function cycleTheme() {
    theme = theme === "system" ? "light" : theme === "light" ? "dark" : "system";
    applyTheme();
  }

  function toggleSource() {
    sourceMode = !sourceMode;
    localStorage.setItem("nonote.source", sourceMode ? "1" : "0");
  }

  function ensureEditor() {
    if (!editorPromise) {
      editorPromise = import("./Editor.svelte").then((m) => {
        editorComp = m.default;
        return m.default;
      });
    }
  }
  $: if (current) ensureEditor();

  $: title = current ? current.split("/").pop().replace(/\.md$/, "") : "nonote";
  $: crumbs = current
    ? current
        .split("/")
        .filter(Boolean)
        .map((part, i) => ({
          label: part.replace(/\.md$/, ""),
          space: i === 0 && spaces.some((s) => s.name === part) ? part : null,
        }))
    : [];
  const PASS_TYPE = "pass" + "word";

  function switchToSpace(name) {
    if (name === activeSpace) return;
    activeSpace = name;
    switchSpace();
  }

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
    spaces = status.spaces || [];
    activeSpace = localStorage.getItem("nonote.space") || (spaces[0] && spaces[0].name) || "";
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

  function rebuild() {
    const roots = [];
    for (const n of tree) {
      if (n.kind === "space") {
        if (n.name === activeSpace) roots.push(...(n.children || []));
      } else {
        roots.push(n);
      }
    }
    const out = [];
    const walk = (nodes, depth) => {
      for (const n of nodes) {
        out.push({ ...n, depth });
        if ((n.kind === "dir" || n.kind === "space") && !collapsed.has(n.path)) walk(n.children || [], depth + 1);
      }
    };
    walk(roots, 0);
    flat = out;
  }

  function switchSpace() {
    localStorage.setItem("nonote.space", activeSpace);
    rebuild();
    const indexNode = flat.find((n) => n.kind === "note" && /(^|\/)index\.md$/i.test(n.path));
    const target = indexNode ? indexNode.path : `${activeSpace}/index.md`;
    openNote(target, true).catch(() => {
      const first = flat.find((n) => n.kind === "note");
      if (first) openNote(first.path, true);
      else {
        current = "";
        content = "";
      }
    });
  }

  function withSpace(path) {
    if (spaces.length <= 1) return path;
    const first = path.split("/")[0];
    if (spaces.some((s) => s.name === first)) return path;
    return `${activeSpace}/${path}`;
  }

  async function loadTree() {
    tree = await api("/api/tree");
    rebuild();
    needLogin = false;
    route();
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
      const fallback = status.default_note || (spaces.length > 1 ? `${activeSpace}/index.md` : "index.md");
      openNote(fallback, false).catch(() => {});
    }
  }

  async function openNote(path, updateHash = true) {
    path = withSpace(path);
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
      if (editorRef) editorRef.focus();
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
    let path = name.includes("/") ? name : dir ? `${dir}/${name}` : spaces.length > 1 ? `${activeSpace}/${name}` : name;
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
    if (editorRef) {
      editorRef.insert(text);
    } else {
      content += text;
    }
    dirty = true;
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
    theme = localStorage.getItem("nonote.theme") || "system";
    sourceMode = localStorage.getItem("nonote.source") === "1";
    applyTheme();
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
      <Mark size={26} />
      <span class="wordmark">NoNote</span>
      <span class="grow"></span>
      <button class="icon-btn" title="新建笔记" on:click={() => openNew("note")}><Icon name="plus" /></button>
      <button class="icon-btn" title="新建文件夹" on:click={() => openNew("dir")}><Icon name="folder" /></button>
    </div>

    {#if spaces.length > 1}
      <div class="spaces">
        <select bind:value={activeSpace} on:change={switchSpace} aria-label="切换 space">
          {#each spaces as s (s.name)}
            <option value={s.name}>{s.name}{s.read_only ? " · 只读" : ""}</option>
          {/each}
        </select>
      </div>
    {/if}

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
      {#if status.auth !== "none"}
        <button class="icon-btn" title="退出登录" on:click={logout}><Icon name="x" size={14} /></button>
      {/if}
    </div>
  </aside>

  <main class="main">
    <header class="topbar">
      <button class="icon-btn menu-btn" title="目录" on:click={() => (sidebarOpen = true)}><Icon name="menu" /></button>
      <div class="title crumbs">
        {#each crumbs as c, i}
          {#if i > 0}<span class="sep">/</span>{/if}
          {#if c.space}
            <button class="crumb" on:click={() => switchToSpace(c.space)}>{c.label}</button>
          {:else}
            <span class="crumb static">{c.label}</span>
          {/if}
        {/each}
      </div>
      {#if dirty || saving}
        <span class="save-state" class:saving>
          <span class="dot"></span>
          <span class="label">{saving ? "保存中" : "有改动"}</span>
        </span>
      {/if}
      <button class="icon-btn" class:active={sourceMode} title={sourceMode ? "渲染模式" : "源码模式"} on:click={toggleSource}>
        <Icon name="code" />
      </button>
      <button class="icon-btn" title={`主题：${themeLabel}`} on:click={cycleTheme}>
        <Icon name={themeIcon} />
      </button>
      <button class="icon-btn" title="上传附件" on:click={() => fileInput.click()}><Icon name="upload" /></button>
      <button class="icon-btn danger" title="删除" on:click={removeCurrent}><Icon name="trash" /></button>
      <input type="file" bind:this={fileInput} on:change={onFile} style="display:none" />
    </header>

    {#if current}
      {#if editorComp}
        <svelte:component
          this={editorComp}
          bind:this={editorRef}
          value={content}
          source={sourceMode}
          onChange={(v) => {
            content = v;
            onInput();
          }}
        />
      {:else}
        <div class="empty">加载编辑器…</div>
      {/if}
    {:else}
      <div class="empty">
        <Mark size={56} />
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
