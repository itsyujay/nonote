<script>
  import { onMount, tick } from "svelte";
  import Icon from "./Icon.svelte";
  import Mark from "./Mark.svelte";
  import { messages } from "./i18n.js";

  let status = { locked: false, encrypted: false, auth: "pass", notes: 0, version: "", spaces: [], default_note: null };
  let spaces = [];
  let activeSpace = "";
  let tree = [];
  let flat = [];
  let collapsed = new Set();
  let current = "";
  let content = "";
  let savedContent = "";
  let baseMtime = 0;
  let dirty = false;
  let saving = false;
  let needLogin = false;
  let passphrase = "";
  let authError = "";
  let searchQuery = "";
  let hits = [];
  let hitIndex = -1;
  let backlinks = [];
  let backlinksPath = "";
  let captureText = "";
  let capturing = false;
  let captureEl;
  let online = typeof navigator === "undefined" ? true : navigator.onLine;
  let sidebarOpen = false;
  let showNew = false;
  let newKind = "note";
  let newName = "";
  let newError = "";
  let renaming = false;
  let renameName = "";
  let renameError = "";
  let renameTarget = "";
  let menuFor = null;
  let menuX = 0;
  let menuY = 0;
  let dragPath = "";
  let dragOverPath = "";
  let toast = "";
  let toastTimer;
  let searchTimer;
  let saveTimer;
  let theme = "system";
  let sourceMode = false;
  let lang = "system";
  let accent = "auto";
  let settingsOpen = false;
  let settingsComp = null;
  let settingsPromise = null;
  let attachmentsOpen = false;
  let attachments = [];
  let trashOpen = false;
  let trashItems = [];
  let previewSrc = "";
  let fileInput;
  let editorRef;
  let editorComp = null;
  let editorPromise = null;
  let searchEl;

  $: resolvedLang = lang === "system" ? (navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en") : lang;
  $: t = (key, ...args) => {
    const table = messages[resolvedLang] || messages.zh;
    let out = table[key] || messages.zh[key] || key;
    args.forEach((v, i) => (out = out.replace(`{${i}}`, v)));
    return out;
  };
  $: themeIcon = theme === "dark" ? "moon" : theme === "light" ? "sun" : "monitor";
  $: themeLabel = t("theme." + theme);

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

  function applyLang() {
    const resolved = lang === "system" ? (navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en") : lang;
    document.documentElement.lang = resolved === "zh" ? "zh-CN" : "en";
    localStorage.setItem("nonote.lang", lang);
  }

  function applyAccent() {
    const root = document.documentElement;
    if (accent === "auto" || !/^#[0-9a-f]{6}$/i.test(accent)) {
      root.style.removeProperty("--accent");
      root.style.removeProperty("--accent-soft");
    } else {
      root.style.setProperty("--accent", accent);
      root.style.setProperty("--accent-soft", `color-mix(in srgb, ${accent} 16%, transparent)`);
    }
    localStorage.setItem("nonote.accent", accent);
  }

  async function uploadImage(file) {
    const form = new FormData();
    form.append("file", file);
    const result = await api("/api/upload", { method: "POST", body: form });
    return result.url;
  }

  function fileUrl(path) {
    return "/files/" + path;
  }

  function fileName(path) {
    return path.split("/").pop();
  }

  function isImageFile(path) {
    return /\.(png|jpe?g|gif|webp|svg|avif|bmp)$/i.test(path);
  }

  function formatSize(bytes) {
    if (!bytes) return "0 KB";
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  }

  async function openAttachments() {
    attachmentsOpen = true;
    try {
      const list = await api("/api/attachments");
      attachments = Array.isArray(list) ? list : [];
    } catch {
      attachments = [];
    }
  }

  function insertAttachment(path) {
    insertAtCursor(`\n[${fileName(path)}](${fileUrl(path)})\n`);
    attachmentsOpen = false;
  }

  async function copyAttachment(path) {
    const md = `[${fileName(path)}](${fileUrl(path)})`;
    try {
      await navigator.clipboard.writeText(md);
      toastMsg(t("attach.copied"));
    } catch {
      toastMsg(t("attach.copyFailed"));
    }
  }

  async function deleteAttachment(path) {
    if (!confirm(t("confirm.delete", path))) return;
    try {
      await api("/api/delete", { method: "POST", ...jsonBody({ path }) });
      markSelfWrite();
      attachments = attachments.filter((a) => a.path !== path);
      await evictCachedFile(path);
      toastMsg(t("toast.deleted"));
      await reloadTreeQuietly();
    } catch (e) {
      toastMsg(e.message);
    }
  }

  async function openTrash() {
    trashOpen = true;
    try {
      const list = await api("/api/trash");
      trashItems = Array.isArray(list) ? list : [];
    } catch {
      trashItems = [];
    }
  }

  async function evictCachedNotes(path) {
    if (typeof caches === "undefined" || !path) return;
    const prefix = path.replace(/\.md$/i, "");
    for (const name of await caches.keys()) {
      const cache = await caches.open(name);
      for (const req of await cache.keys()) {
        const url = new URL(req.url);
        if (url.pathname !== "/api/note") continue;
        const cached = url.searchParams.get("path") || "";
        if (cached === path || cached.startsWith(prefix + "/")) await cache.delete(req);
      }
    }
  }

  async function evictCachedFile(path) {
    if (typeof caches === "undefined" || !path) return;
    for (const name of await caches.keys()) {
      const cache = await caches.open(name);
      for (const req of await cache.keys()) {
        const url = new URL(req.url);
        if (url.pathname === "/files/" + path.replace(/^\/+/, "")) await cache.delete(req);
      }
    }
  }

  async function evictTreeCache() {
    if (typeof caches === "undefined") return;
    for (const name of await caches.keys()) {
      const cache = await caches.open(name);
      for (const req of await cache.keys()) {
        if (new URL(req.url).pathname === "/api/tree") await cache.delete(req);
      }
    }
  }

  async function cacheNoteCopy(path, content) {
    if (typeof caches === "undefined" || !path) return;
    const url = "/api/note?path=" + encodeURIComponent(path);
    const body = JSON.stringify({ path, content, mtime: Date.now() });
    for (const name of await caches.keys()) {
      if (!name.includes("-notes-")) continue;
      const cache = await caches.open(name);
      await cache.put(
        url,
        new Response(body, { headers: { "Content-Type": "application/json" } })
      );
    }
  }

  async function restoreTrash(item) {
    try {
      const r = await api("/api/restore", { method: "POST", ...jsonBody({ name: item.name }) });
      markSelfWrite();
      trashItems = trashItems.filter((x) => x.name !== item.name);
      if (item.original) await evictCachedNotes(item.original);
      await evictTreeCache();
      await reloadTreeQuietly();
      toastMsg(t("trash.restored", r.path));
    } catch (e) {
      toastMsg(e.message);
    }
  }

  async function purgeTrash(item) {
    if (!confirm(t("trash.purgeConfirm", item.original || item.name))) return;
    try {
      await api("/api/purge", { method: "POST", ...jsonBody({ name: item.name }) });
      trashItems = trashItems.filter((x) => x.name !== item.name);
      if (item.original) await evictCachedNotes(item.original);
      toastMsg(t("trash.purged"));
    } catch (e) {
      toastMsg(e.message);
    }
  }

  async function emptyTrash() {
    if (!trashItems.length) return;
    if (!confirm(t("trash.emptyConfirm", trashItems.length))) return;
    const items = [...trashItems];
    let done = 0;
    for (const item of items) {
      try {
        await api("/api/purge", { method: "POST", ...jsonBody({ name: item.name }) });
        if (item.original) await evictCachedNotes(item.original);
        done++;
      } catch {}
    }
    trashItems = [];
    toastMsg(t("trash.emptied", done));
  }

  async function openSettings() {
    if (!settingsPromise) {
      settingsPromise = import("./Settings.svelte").then((m) => {
        settingsComp = m.default;
        return m.default;
      });
    }
    await settingsPromise;
    settingsOpen = true;
  }

  function ensureEditor() {
    if (!editorPromise) {
      editorPromise = import("./next/NextEditor.svelte").then((m) => {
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

  let skipRoute = false;

  async function loadTree() {
    tree = await api("/api/tree");
    rebuild();
    needLogin = false;
    if (!skipRoute) route();
  }

  function toggle(path) {
    if (collapsed.has(path)) collapsed.delete(path);
    else collapsed.add(path);
    collapsed = new Set(collapsed);
    rebuild();
  }

  function openTreeRow(node) {
    if (node.kind === "dir") toggle(node.path);
    else if (node.kind === "file") window.open(fileUrl(node.path), "_blank", "noopener");
    else openNote(node.path);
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

  function syncSpace(path) {
    const space = path.split("/")[0];
    if (space !== activeSpace && spaces.some((s) => s.name === space)) {
      activeSpace = space;
      localStorage.setItem("nonote.space", activeSpace);
      rebuild();
    }
  }

  async function openNote(path, updateHash = true) {
    path = withSpace(path);
    baseMtime = 0;
    if (dirty) await save();
    const cached = noteCache.get(path);
    if (cached) {
      current = path;
      content = cached.text;
      savedContent = cached.text;
      dirty = false;
      syncSpace(path);
      if (updateHash) history.replaceState(null, "", "#/note/" + encodeURIComponent(path));
      sidebarOpen = false;
      prefetchAround(path);
      refreshNote(path, cached.at);
      syncMeta();
      loadBacklinks(path);
      tick().then(() => {
        if (editorRef) editorRef.focus();
      });
      return;
    }
    try {
      const r = await api("/api/note?path=" + encodeURIComponent(path));
      current = r.path;
      content = r.content;
      savedContent = r.content;
      baseMtime = r.mtime || 0;
      dirty = false;
      syncSpace(r.path);
      rememberNote(r.path, r.content);
      if (updateHash) history.replaceState(null, "", "#/note/" + encodeURIComponent(r.path));
      sidebarOpen = false;
      prefetchAround(r.path);
      syncMeta();
      loadBacklinks(r.path);
      await tick();
      if (editorRef) editorRef.focus();
    } catch (e) {
      if (e.message !== "login required") {
        toastMsg(!navigator.onLine ? t("app.offlineNote") : e.message);
        throw e;
      }
    }
  }

  async function save() {
    if (!current || !dirty) return;
    saving = true;
    const snapshot = content;
    const path = current;
    try {
      const payload = { path, content: snapshot };
      if (baseMtime) payload.base_mtime = baseMtime;
      let result;
      try {
        result = await api("/api/note", { method: "PUT", ...jsonBody(payload) });
      } catch (err) {
        if (!/changed on the server/i.test(String(err && err.message))) throw err;
        if (!confirm(t("save.conflict"))) {
          toastMsg(t("save.conflictKept"));
          return;
        }
        result = await api("/api/note", {
          method: "PUT",
          ...jsonBody({ path, content: snapshot }),
        });
      }
      if (result && result.mtime) baseMtime = result.mtime;
      if (current !== path) return;
      savedContent = snapshot;
      dirty = content !== savedContent;
      rememberNote(path, snapshot);
      markSelfWrite();
      evictCachedNotes(path);
      cacheNoteCopy(path, snapshot);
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

  const noteCache = new Map();
  const NOTE_CACHE_MAX = 40;

  function rememberNote(path, text) {
    const key = withSpace(path);
    noteCache.delete(key);
    noteCache.set(key, { text, at: Date.now() });
    while (noteCache.size > NOTE_CACHE_MAX) noteCache.delete(noteCache.keys().next().value);
  }

  async function prefetchNote(path) {
    if (!path || !path.endsWith(".md")) return;
    const key = withSpace(path);
    if (noteCache.has(key)) return;
    try {
      const r = await api("/api/note?path=" + encodeURIComponent(key));
      rememberNote(r.path, r.content);
    } catch {}
  }

  let hoverTimer;
  function hoverPrefetch(path) {
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => prefetchNote(path), 140);
  }

  const QUEUE_KEY = "nonote.queue";

  function readQueue() {
    try {
      const list = JSON.parse(localStorage.getItem(QUEUE_KEY) || "[]");
      return Array.isArray(list) ? list : [];
    } catch {
      return [];
    }
  }

  function writeQueue(list) {
    localStorage.setItem(QUEUE_KEY, JSON.stringify(list));
  }

  async function flushQueue() {
    const queued = readQueue();
    if (!queued.length || !navigator.onLine) return;
    const rest = [];
    let sent = 0;
    for (const item of queued) {
      try {
        await api("/api/capture", { method: "POST", ...jsonBody({ text: item.text }) });
        sent++;
      } catch {
        rest.push(item);
      }
    }
    writeQueue(rest);
    if (sent) {
      noteCache.clear();
      toastMsg(t("capture.flushed", sent));
      if (current) syncMeta();
    }
  }

  function prefetchAround(path) {
    const at = flat.findIndex((n) => withSpace(n.path) === path);
    if (at < 0) return;
    for (let k = at + 1; k <= at + 3 && k < flat.length; k++) {
      if (flat[k].kind === "note") prefetchNote(flat[k].path);
    }
    for (let k = at - 1; k >= at - 2 && k >= 0; k--) {
      if (flat[k].kind === "note") prefetchNote(flat[k].path);
    }
  }

  async function refreshNote(path, cachedAt) {
    if (Date.now() - cachedAt < 15000) return;
    try {
      const r = await api("/api/note?path=" + encodeURIComponent(path));
      if (current !== path && current !== r.path) return;
      if (dirty || content !== savedContent) return;
      if (r.content !== content) {
        content = r.content;
        savedContent = r.content;
      }
      rememberNote(r.path, r.content);
    } catch {}
  }

  // ---- live refresh: notice edits made by agents or other tabs ----
  let lastMeta = null;
  let lastRev = null;
  let selfWriteUntil = 0;

  function markSelfWrite() {
    selfWriteUntil = Date.now() + 4000;
  }

  async function syncMeta() {
    if (!current) {
      lastMeta = null;
      return;
    }
    try {
      const m = await api("/api/meta?path=" + encodeURIComponent(current));
      if (current === m.path) {
        lastMeta = m;
        lastRev = m.rev;
        baseMtime = m.mtime;
      }
    } catch {
      lastMeta = null;
    }
  }

  async function pollChanges() {
    if (navigator.onLine && readQueue().length) flushQueue();
    if (!current || dirty || saving || needLogin || document.visibilityState === "hidden") return;
    let m;
    try {
      m = await api("/api/meta?path=" + encodeURIComponent(current));
    } catch (e) {
      if (navigator.onLine && /not found/i.test(String(e && e.message))) {
        const gone = current;
        toastMsg(t("note.gone"));
        noteCache.delete(gone);
        await evictCachedNotes(gone);
        clearOpenNote();
        await reloadTreeQuietly();
        await openFallback();
      }
      return;
    }
    if (m.path !== current) return;
    const self = Date.now() < selfWriteUntil;
    if (m.rev !== lastRev) {
      const first = lastRev === null;
      lastRev = m.rev;
      if (!first && !self) {
        reloadTreeQuietly();
        loadBacklinks(current);
      }
    }
    const prev = lastMeta;
    lastMeta = m;
    if (!prev || prev.path !== m.path || self) return;
    if (prev.mtime === m.mtime && prev.size === m.size) return;
    try {
      const note = await api("/api/note?path=" + encodeURIComponent(m.path));
      rememberNote(note.path, note.content);
      if (note.content !== savedContent) {
        content = note.content;
        savedContent = note.content;
        baseMtime = m.mtime;
        dirty = false;
        toastMsg(t("note.updated"));
      }
      loadBacklinks(m.path);
    } catch {}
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
      markSelfWrite();
      await evictTreeCache();
      skipRoute = true;
      try {
        await loadTree();
      } finally {
        skipRoute = false;
      }
      if (newKind === "note") await openNote(path);
    } catch (e) {
      newError = e.message;
    }
  }

  function openRename(path = current) {
    if (!path) return;
    renameTarget = path;
    const file = path.split("/").pop();
    renameName = path.endsWith(".md") ? file.replace(/\.md$/i, "") : file;
    renameError = "";
    renaming = true;
  }

  async function submitRename() {
    const name = renameName.trim();
    const source = renameTarget;
    if (!name || !source) return;
    if (dirty) await save();
    const isNote = source.endsWith(".md");
    const dir = source.includes("/") ? source.slice(0, source.lastIndexOf("/") + 1) : "";
    let target = name.includes("/") ? name : dir + name;
    if (isNote && !/\.md$/i.test(target)) target += ".md";
    target = withSpace(target);
    if (target === source) {
      renaming = false;
      return;
    }
    const nextOpen =
      current === source
        ? target
        : current.startsWith(source + "/")
          ? target + current.slice(source.length)
          : null;
    try {
      await api("/api/move", { method: "POST", ...jsonBody({ from: source, to: target }) });
      noteCache.delete(source);
      noteCache.delete(target);
      await evictCachedNotes(source);
      await evictCachedNotes(target);
      await evictTreeCache();
      renaming = false;
      markSelfWrite();
      if (nextOpen) current = "";
      skipRoute = true;
      try {
        await loadTree();
      } finally {
        skipRoute = false;
      }
      if (nextOpen) await openNote(nextOpen, true);
    } catch (e) {
      renameError = e.message;
    }
  }

  function openRowMenu(event, node) {
    event.stopPropagation();
    event.preventDefault();
    const rect = event.currentTarget.getBoundingClientRect();
    menuFor = node;
    menuX = Math.min(rect.right + 4, window.innerWidth - 168);
    menuY = Math.min(rect.bottom + 4, window.innerHeight - 96);
  }

  function closeMenu() {
    menuFor = null;
  }

  function folderOf(path) {
    return path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
  }

  function onRowDragStart(event, node) {
    if (node.kind === "space") return;
    dragPath = node.path;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", node.path);
  }

  function onRowDragOver(event, node) {
    if (!dragPath) return;
    const target = node.kind === "dir" ? node.path : folderOf(node.path);
    if (!target || target === dragPath || target.startsWith(dragPath + "/")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    dragOverPath = target;
  }

  function onRowDragLeave(event, node) {
    const target = node.kind === "dir" ? node.path : folderOf(node.path);
    if (dragOverPath === target) dragOverPath = "";
  }

  async function onRowDrop(event, node) {
    if (!dragPath) return;
    event.preventDefault();
    const source = dragPath;
    const targetDir = node.kind === "dir" ? node.path : folderOf(node.path);
    dragPath = "";
    dragOverPath = "";
    if (!targetDir || targetDir === source || targetDir.startsWith(source + "/")) return;
    if (folderOf(source) === targetDir) return;
    const name = source.split("/").pop();
    const target = targetDir + "/" + name;
    const nextOpen =
      current === source
        ? target
        : current.startsWith(source + "/")
          ? target + current.slice(source.length)
          : null;
    try {
      await api("/api/move", { method: "POST", ...jsonBody({ from: source, to: target }) });
      noteCache.delete(source);
      noteCache.delete(target);
      await evictCachedNotes(source);
      await evictCachedNotes(target);
      await evictTreeCache();
      markSelfWrite();
      if (nextOpen) current = "";
      await reloadTreeQuietly();
      if (nextOpen) await openNote(nextOpen, true);
      toastMsg(t("toast.moved", target));
    } catch (e) {
      toastMsg(e.message);
    }
  }

  function clearOpenNote() {
    current = "";
    content = "";
    savedContent = "";
    baseMtime = 0;
    dirty = false;
    backlinks = [];
    backlinksPath = "";
    if (location.hash) history.replaceState(null, "", "#/");
  }

  async function openFallback() {
    const node = flat.find((n) => n.kind === "note");
    if (node) await openNote(node.path, true);
  }

  async function deleteNode(path) {
    if (!path) return;
    if (!confirm(t("confirm.delete", path))) return;
    try {
      await api("/api/delete", { method: "POST", ...jsonBody({ path }) });
      noteCache.delete(path);
      await evictCachedNotes(path);
      await evictTreeCache();
      markSelfWrite();
      const affected = current === path || current.startsWith(path + "/");
      if (affected) clearOpenNote();
      await reloadTreeQuietly();
      if (affected) await openFallback();
      toastMsg(t("toast.deleted"));
    } catch (e) {
      toastMsg(e.message);
    }
  }

  async function removeCurrent() {
    if (!current) return;
    await deleteNode(current);
  }

  async function onFile(e) {
    const f = e.target.files && e.target.files[0];
    if (!f) return;
    const fd = new FormData();
    fd.append("file", f);
    try {
      const r = await api("/api/upload", { method: "POST", body: fd });
      insertAtCursor(`\n[${f.name}](${r.url})\n`);
      toastMsg(t("toast.uploaded"));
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
    hitIndex = -1;
    clearTimeout(searchTimer);
    searchTimer = setTimeout(doSearch, 220);
  }

  async function doSearch() {
    if (!searchQuery.trim()) {
      hits = [];
      hitIndex = -1;
      return;
    }
    try {
      const r = await api("/api/search?q=" + encodeURIComponent(searchQuery));
      hits = r.hits || [];
      hitIndex = hits.length ? 0 : -1;
    } catch {
      hits = [];
      hitIndex = -1;
    }
  }

  function scrollToHit() {
    const el = document.querySelectorAll(".hits .hit")[hitIndex];
    if (el) el.scrollIntoView({ block: "nearest" });
  }

  function onSearchKey(e) {
    if (e.key === "ArrowDown" && hits.length) {
      e.preventDefault();
      hitIndex = hitIndex + 1 >= hits.length ? 0 : hitIndex + 1;
      scrollToHit();
    } else if (e.key === "ArrowUp" && hits.length) {
      e.preventDefault();
      hitIndex = hitIndex <= 0 ? hits.length - 1 : hitIndex - 1;
      scrollToHit();
    } else if (e.key === "Enter") {
      const hit = hits[hitIndex >= 0 ? hitIndex : 0];
      if (hit) {
        e.preventDefault();
        pickHit(hit);
      }
    } else if (e.key === "Escape") {
      searchQuery = "";
      hits = [];
      hitIndex = -1;
      e.currentTarget.blur();
    }
  }

  function escapeHtml(s) {
    return String(s)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function highlight(text, query) {
    const safe = escapeHtml(text || "");
    const terms = (query || "")
      .trim()
      .split(/\s+/)
      .filter(Boolean)
      .map((term) => term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
    if (!terms.length) return safe;
    return safe.replace(new RegExp(`(${terms.join("|")})`, "gi"), "<mark>$1</mark>");
  }

  async function loadBacklinks(path) {
    if (!path) {
      backlinks = [];
      return;
    }
    try {
      const list = await api("/api/backlinks?path=" + encodeURIComponent(path));
      if (current === path) {
        backlinks = Array.isArray(list) ? list : [];
        backlinksPath = path;
      }
    } catch {
      if (current === path) {
        backlinks = [];
        backlinksPath = path;
      }
    }
  }

  function pickHit(h) {
    searchQuery = "";
    hits = [];
    hitIndex = -1;
    openNote(h.path, true);
  }

  async function reloadTreeQuietly() {
    skipRoute = true;
    try {
      await loadTree();
    } finally {
      skipRoute = false;
    }
  }

  async function submitCapture() {
    const text = captureText.trim();
    if (!text || capturing) return;
    capturing = true;
    try {
      const r = await api("/api/capture", { method: "POST", ...jsonBody({ text }) });
      captureText = "";
      toastMsg(t("capture.saved"));
      noteCache.delete(r.path);
      markSelfWrite();
      await evictTreeCache();
      await reloadTreeQuietly();
      try {
        const note = await api("/api/note?path=" + encodeURIComponent(r.path));
        rememberNote(note.path, note.content);
        cacheNoteCopy(note.path, note.content);
        if (current === note.path && !dirty) {
          content = note.content;
          savedContent = note.content;
        }
      } catch {}
    } catch (e) {
      const offline =
        !navigator.onLine || /failed to fetch|network|load failed|fetch/i.test(String(e && e.message));
      if (offline) {
        const queued = readQueue();
        queued.push({ text, at: Date.now() });
        writeQueue(queued);
        captureText = "";
        toastMsg(t("capture.queued"));
      } else {
        toastMsg(t("capture.failed", e.message));
      }
    } finally {
      capturing = false;
      tick().then(() => captureEl && captureEl.focus());
    }
  }

  async function openToday() {
    try {
      const r = await api("/api/today", { method: "POST", ...jsonBody({}) });
      await evictTreeCache();
      await reloadTreeQuietly();
      await openNote(r.path);
    } catch (e) {
      toastMsg(e.message);
    }
  }

  async function openWiki(name) {
    const want = (name || "").trim().replace(/\.md$/i, "").toLowerCase();
    if (!want) return;
    const stem = (n) => n.name.replace(/\.md$/i, "").toLowerCase();
    const dir = current && current.includes("/") ? current.slice(0, current.lastIndexOf("/")) : "";
    const local = flat.filter((n) => n.kind === "note");
    const elsewhere = [];
    const visit = (nodes) => {
      for (const n of nodes) {
        if (n.kind === "note") {
          if (!local.some((l) => l.path === n.path)) elsewhere.push(n);
        } else if (n.children) {
          visit(n.children);
        }
      }
    };
    visit(tree);
    const hit =
      (dir && local.find((n) => stem(n) === want && n.path.startsWith(dir + "/"))) ||
      local.find((n) => stem(n) === want) ||
      local.find((n) => n.path.toLowerCase().endsWith("/" + want + ".md")) ||
      elsewhere.find((n) => stem(n) === want) ||
      elsewhere.find((n) => n.path.toLowerCase().endsWith("/" + want + ".md"));
    if (!hit) {
      const clean = (name || "")
        .trim()
        .replace(/\.md$/i, "")
        .replace(/[\\/]+/g, " ")
        .replace(/\s+/g, " ")
        .trim();
      if (!clean || clean === "." || clean === ".." || clean.length > 80) {
        toastMsg(t("toast.wikiMissing", name));
        return;
      }
      const dir = current && current.includes("/") ? current.slice(0, current.lastIndexOf("/")) : "";
      const path = withSpace(dir ? `${dir}/${clean}.md` : `${clean}.md`);
      try {
        await api("/api/note", {
          method: "PUT",
          ...jsonBody({ path, content: `# ${clean}\n` }),
        });
        markSelfWrite();
        await reloadTreeQuietly();
        toastMsg(t("toast.wikiCreated", clean));
        await openNote(path);
      } catch (e) {
        toastMsg(e.message);
      }
      return;
    }
    const space = hit.path.split("/")[0];
    if (space !== activeSpace && spaces.some((s) => s.name === space)) {
      activeSpace = space;
      localStorage.setItem("nonote.space", activeSpace);
      rebuild();
    }
    openNote(hit.path);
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
      authError = e.message === "login required" ? t("auth.wrong") : e.message;
    }
  }

  async function logout() {
    try {
      await api("/api/logout", { method: "POST" });
    } catch {}
    if (typeof caches !== "undefined") {
      caches
        .keys()
        .then((keys) => Promise.all(keys.map((key) => caches.delete(key))))
        .catch(() => {});
    }
    needLogin = true;
    noteCache.clear();
    current = "";
    content = "";
  }

  onMount(() => {
    theme = localStorage.getItem("nonote.theme") || "system";
    lang = localStorage.getItem("nonote.lang") || "system";
    accent = localStorage.getItem("nonote.accent") || "auto";
    sourceMode = localStorage.getItem("nonote.source") === "1";
    applyTheme();
    applyLang();
    applyAccent();
    boot();
    flushQueue();
    const onOnline = () => {
      online = true;
      flushQueue();
    };
    const onOffline = () => {
      online = false;
    };
    window.addEventListener("online", onOnline);
    window.addEventListener("offline", onOffline);
    const onKey = (e) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        if (searchEl) searchEl.focus();
      }
      if (e.key === "Escape") {
        previewSrc = "";
        attachmentsOpen = false;
        trashOpen = false;
        closeMenu();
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
    const poll = setInterval(pollChanges, 4000);
    const onVisible = () => {
      if (document.visibilityState === "visible") pollChanges();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("hashchange", route);
      window.removeEventListener("online", onOnline);
      window.removeEventListener("offline", onOffline);
      document.removeEventListener("visibilitychange", onVisible);
      clearInterval(poll);
    };
  });
</script>

<div class="app">
  {#if sidebarOpen}
    <button type="button" class="scrim" aria-label={t("app.closeMenu")} on:click={() => (sidebarOpen = false)}></button>
  {/if}

  <aside class="sidebar" class:open={sidebarOpen}>
    <div class="brand">
      <Mark size={26} />
      <span class="wordmark">NoNote</span>
      <span class="grow"></span>
      <button class="icon-btn" title={t("app.newNote")} on:click={() => openNew("note")}><Icon name="plus" /></button>
      <button class="icon-btn" title={t("app.newFolder")} on:click={() => openNew("dir")}><Icon name="folder" /></button>
    </div>

    {#if spaces.length > 1}
      <div class="spaces">
        <select bind:value={activeSpace} on:change={switchSpace} aria-label={t("app.space")}>
          {#each spaces as s (s.name)}
            <option value={s.name}>{s.name}{s.read_only ? " · " + t("app.readonly") : ""}</option>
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
          on:keydown={onSearchKey}
          on:focus={doSearch}
          placeholder={t("app.search")}
        />
      </div>
      {#if hits.length}
        <div class="hits">
          {#each hits as h, i (h.path)}
            <button
              class="hit"
              class:active={i === hitIndex}
              on:click={() => pickHit(h)}
              on:mouseenter={() => { hitIndex = i; hoverPrefetch(h.path); }}
            >
              <div class="h-path">{@html highlight(h.path, searchQuery)}</div>
              <div class="h-title">{@html highlight(h.title, searchQuery)}</div>
              <div class="h-snip">{@html highlight(h.snippet, searchQuery)}</div>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    <div class="capture-wrap">
      <div class="field">
        <Icon name="pencil" size={14} />
        <input
          bind:this={captureEl}
          bind:value={captureText}
          placeholder={t("capture.placeholder")}
          on:keydown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              submitCapture();
            } else if (e.key === "Escape") {
              captureText = "";
              e.currentTarget.blur();
            }
          }}
        />
        <button class="icon-btn" title={t("capture.openToday")} on:click={openToday}>
          <Icon name="calendar" size={15} />
        </button>
      </div>
    </div>

    <div class="tree">
      {#each flat as node (node.path)}
        <button
          class="row"
          class:active={node.path === current}
          class:drag-over={node.kind === "dir" && dragOverPath === node.path}
          draggable={node.kind !== "space"}
          style={`padding-left:${8 + node.depth * 14}px`}
          on:click={(e) => {
            if (e.target.closest && e.target.closest(".row-more")) return;
            openTreeRow(node);
          }}
          on:mouseenter={() => node.kind === "note" && hoverPrefetch(node.path)}
          on:focus={() => node.kind === "note" && hoverPrefetch(node.path)}
          on:dragstart={(e) => onRowDragStart(e, node)}
          on:dragover={(e) => onRowDragOver(e, node)}
          on:dragleave={(e) => onRowDragLeave(e, node)}
          on:drop={(e) => onRowDrop(e, node)}
          on:dragend={() => {
            dragPath = "";
            dragOverPath = "";
          }}
        >
          {#if node.kind === "dir"}
            <span class="caret" class:open={!collapsed.has(node.path)}><Icon name="chevron" size={13} /></span>
          {:else}
            <span class="spacer"></span>
          {/if}
          <span class="name">{node.name}</span>
          <span
            class="row-more"
            role="button"
            tabindex="-1"
            title={t("app.more")}
            on:click={(e) => openRowMenu(e, node)}
            on:keydown={(e) => {
              if (e.key === "Enter" || e.key === " ") openRowMenu(e, node);
            }}
          ><Icon name="dots" size={14} /></span>
        </button>
      {/each}
    </div>

    {#if backlinks.length && backlinksPath === current}
      <div class="backlinks">
        <div class="backlinks-head">
          <span>{t("backlinks.title")}</span>
          <span>{backlinks.length}</span>
        </div>
        <div class="backlinks-list">
          {#each backlinks as b (b.path)}
            <button class="backlink" title={b.path} on:click={() => openNote(b.path)}>
              <span class="bl-title">{b.title}</span>
              <span class="bl-path">{b.path.split("/").slice(1, -1).join(" / ")}</span>
            </button>
          {/each}
        </div>
      </div>
    {/if}

    <div class="side-foot">
      <span>{status.notes} {t("app.notes")}</span>
      <span class="grow"></span>
      <button class="icon-btn" title={t("app.trash")} on:click={openTrash}><Icon name="trash" size={14} /></button>
      {#if status.auth !== "none"}
        <button class="icon-btn" title={t("app.logout")} on:click={logout}><Icon name="x" size={14} /></button>
      {/if}
    </div>
  </aside>

  <main class="main">
    <header class="topbar">
      <button class="icon-btn menu-btn" title={t("app.menu")} on:click={() => (sidebarOpen = true)}><Icon name="menu" /></button>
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
      {#if !online}
        <span class="save-state offline">
          <span class="dot"></span>
          <span class="label">{t("app.offline")}</span>
        </span>
      {/if}
      {#if dirty || saving}
        <span class="save-state" class:saving>
          <span class="dot"></span>
          <span class="label">{saving ? t("save.saving") : t("save.dirty")}</span>
        </span>
      {/if}
      <button class="icon-btn" class:active={sourceMode} title={sourceMode ? t("app.render") : t("app.source")} on:click={toggleSource}>
        <Icon name="code" />
      </button>
      <button class="icon-btn" title={t("theme.title", themeLabel)} on:click={cycleTheme}>
        <Icon name={themeIcon} />
      </button>
      <button class="icon-btn" title={t("app.settings")} on:click={openSettings}>
        <Icon name="settings" />
      </button>
      <button class="icon-btn" title={t("app.upload")} on:click={() => fileInput.click()}><Icon name="upload" /></button>
      <button class="icon-btn" title={t("attach.title")} on:click={openAttachments}><Icon name="paperclip" /></button>
      <button class="icon-btn" title={t("app.rename")} on:click={() => openRename()}><Icon name="pencil" /></button>
      <button class="icon-btn danger" title={t("app.delete")} on:click={removeCurrent}><Icon name="trash" /></button>
      <input type="file" bind:this={fileInput} on:change={onFile} style="display:none" />
    </header>

    {#if current}
      {#if editorComp}
        <svelte:component
          this={editorComp}
          bind:this={editorRef}
          value={content}
          source={sourceMode}
          space={activeSpace}
          onUpload={uploadImage}
          onWiki={openWiki}
          onPreview={(src) => (previewSrc = src)}
          onChange={(v) => {
            content = v;
            onInput();
          }}
        />
      {:else}
        <div class="empty">{t("app.loadingEditor")}</div>
      {/if}
    {:else}
      <div class="empty">
        <Mark size={56} />
        <div>{t("app.empty")}</div>
      </div>
    {/if}
  </main>
</div>

{#if needLogin}
  <div class="overlay">
    <form class="card" on:submit|preventDefault={submitAuth}>
      <h2>{status.locked ? t("auth.unlockTitle") : t("auth.loginTitle")}</h2>
      <p>{status.locked ? t("auth.unlockHint") : t("auth.loginHint")}</p>
      <label for="pass">{t("auth.passphrase")}</label>
      <input
        id="pass"
        class="pass-input"
        type={PASS_TYPE}
        bind:value={passphrase}
      />
      <div class="err">{authError}</div>
      <button class="btn primary" type="submit">{t("auth.continue")}</button>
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
      <h2>{newKind === "note" ? t("new.noteTitle") : t("new.folderTitle")}</h2>
      <p>{t("new.hint")}</p>
      <label for="newname">{t("new.name")}</label>
      <input id="newname" type="text" bind:value={newName} placeholder={newKind === "note" ? t("new.notePlaceholder") : t("new.folderPlaceholder")} />
      <div class="err">{newError}</div>
      <div style="display:flex;gap:8px;justify-content:flex-end">
        <button class="btn" type="button" on:click={() => (showNew = false)}>{t("new.cancel")}</button>
        <button class="btn primary" type="submit">{t("new.create")}</button>
      </div>
    </form>
  </div>
{/if}

{#if renaming}
  <div
    class="overlay"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    on:click|self={() => (renaming = false)}
    on:keydown={(e) => {
      if (e.key === "Escape") renaming = false;
    }}
  >
    <form class="card" on:submit|preventDefault={submitRename}>
      <h2>{t("rename.title")}</h2>
      <p>{t("rename.hint")}</p>
      <label for="renamename">{t("new.name")}</label>
      <input id="renamename" type="text" bind:value={renameName} />
      <div class="err">{renameError}</div>
      <div style="display:flex;gap:8px;justify-content:flex-end">
        <button class="btn" type="button" on:click={() => (renaming = false)}>{t("new.cancel")}</button>
        <button class="btn primary" type="submit">{t("rename.save")}</button>
      </div>
    </form>
  </div>
{/if}

{#if settingsOpen && settingsComp}
  <svelte:component
    this={settingsComp}
    {t}
    {theme}
    {accent}
    {lang}
    onTheme={(mode) => { theme = mode; applyTheme(); }}
    onAccent={(color) => { accent = color; applyAccent(); }}
    onLang={(value) => { lang = value; applyLang(); }}
    onClose={() => (settingsOpen = false)}
  />
{/if}

{#if attachmentsOpen}
  <div
    class="overlay"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    on:click|self={() => (attachmentsOpen = false)}
    on:keydown={(e) => {
      if (e.key === "Escape") attachmentsOpen = false;
    }}
  >
    <div class="card files-card">
      <div class="settings-head">
        <h2>{t("attach.title")}</h2>
        <button class="icon-btn" title={t("settings.close")} on:click={() => (attachmentsOpen = false)}>
          <Icon name="x" />
        </button>
      </div>
      {#if attachments.length === 0}
        <p class="files-empty">{t("attach.empty")}</p>
      {:else}
        <div class="files-grid">
          {#each attachments as a (a.path)}
            <div class="file-item">
              <a class="file-thumb" href={fileUrl(a.path)} target="_blank" rel="noopener" title={a.name}>
                {#if isImageFile(a.path)}
                  <img src={fileUrl(a.path)} alt={a.name} loading="lazy" />
                {:else}
                  <Icon name="file" size={26} />
                {/if}
              </a>
              <div class="file-name" title={a.path}>{a.name}</div>
              <div class="file-meta">{formatSize(a.size)}</div>
              <div class="file-actions">
                <button class="btn" on:click={() => insertAttachment(a.path)}>{t("attach.insert")}</button>
                <button class="btn" on:click={() => copyAttachment(a.path)}>{t("attach.copy")}</button>
                <button class="icon-btn danger" title={t("app.delete")} on:click={() => deleteAttachment(a.path)}>
                  <Icon name="trash" size={14} />
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if previewSrc}
  <div class="lightbox" role="dialog" aria-modal="true" tabindex="-1" on:click={() => (previewSrc = "")}>
    <img src={previewSrc} alt="" />
  </div>
{/if}

{#if menuFor}
  <button type="button" class="menu-scrim" aria-label={t("settings.close")} on:click={closeMenu}></button>
  <div class="row-menu" role="menu" style={`left:${menuX}px; top:${menuY}px`}>
    <button
      role="menuitem"
      on:click={() => {
        const path = menuFor.path;
        closeMenu();
        openRename(path);
      }}
    >{t("app.rename")}</button>
    <button
      role="menuitem"
      class="danger"
      on:click={() => {
        const path = menuFor.path;
        closeMenu();
        deleteNode(path);
      }}
    >{t("app.delete")}</button>
  </div>
{/if}

{#if trashOpen}
  <div
    class="overlay"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    on:click|self={() => (trashOpen = false)}
    on:keydown={(e) => {
      if (e.key === "Escape") trashOpen = false;
    }}
  >
    <div class="card trash-card">
      <div class="settings-head">
        <h2>{t("trash.title")}</h2>
        {#if trashItems.length}
          <button class="btn" on:click={emptyTrash}>{t("trash.emptyAction")}</button>
        {/if}
        <button class="icon-btn" title={t("settings.close")} on:click={() => (trashOpen = false)}>
          <Icon name="x" />
        </button>
      </div>
      {#if trashItems.length === 0}
        <p class="files-empty">{t("trash.empty")}</p>
      {:else}
        <div class="trash-list">
          {#each trashItems as item (item.name)}
            <div class="trash-item">
              <div class="trash-main">
                <div class="trash-name">{item.original || item.name}</div>
                <div class="trash-meta">
                  {item.kind === "dir" ? t("trash.folder") : t("trash.file")}
                  · {new Date(item.at).toLocaleString()}{item.original ? "" : " · " + t("trash.unknown")}
                </div>
              </div>
              <button class="btn" disabled={!item.original} on:click={() => restoreTrash(item)}>
                {t("trash.restore")}
              </button>
              <button class="icon-btn danger" title={t("trash.purge")} on:click={() => purgeTrash(item)}>
                <Icon name="trash" size={14} />
              </button>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>
{/if}

{#if toast}
  <div class="toast">{toast}</div>
{/if}
