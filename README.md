# nonote

Fast, file-first, encrypted notes — with a built-in MCP endpoint.

nonote is a single Rust binary that serves a folder of plain Markdown files as a web app. Folders are folders, notes are `.md` files, and agents can read or write them through the filesystem or the built-in MCP server. Encryption is at rest, so the disk and backups hold ciphertext while the unlocked server still supports search and agent access.

- **File-first** — no database for content. Point it at any folder of Markdown.
- **Fast** — server-rendered shell, ~31 KB gzip initial JS, in-memory search, one binary.
- **Instant switching** — note bodies are cached in memory and prefetched on hover and around the open note, so switching is usually a repaint, not a request.
- **Spaces** — mount several folders in one server (`notes`, `memory`, …); per-space encryption and read-only flags; switch in the sidebar.
- **Self-built editor** — our own block parser + contenteditable; 7.2 KB gzip, no editor framework.
- **Encrypted at rest** — Argon2id key derivation, ChaCha20-Poly1305 per file, path-bound AAD.
- **Real folder tree** — create, nest and move folders and notes; hover a row for rename/delete, drag a row onto a folder to move it, and deleting the open note opens the first remaining one.
- **Built-in MCP** — `list_tree`, `read_note`, `write_note`, `append_note`, `edit_note`, `search_notes`, `move_path`, `create_folder`, `delete_path`, `list_attachments`.
- **Live refresh** — the open note notices edits made by agents or other devices within a few seconds, and the sidebar updates when notes move; saving compares the mtime you loaded, so a note changed elsewhere asks before it is overwritten.
- **Links** — a backlinks panel under the tree lists notes that reference the open note; clicking an unresolved `[[wiki]]` link creates it.
- **Search** — full-text with highlighted hits, ↑/↓ and Enter to pick, Ctrl/Cmd+K to focus.
- **PWA capture** — install on a phone, share text to nonote, or use `POST /capture`.
- **Offline read** — a service worker caches the shell, the tree and note bodies you have opened (or hovered), so recent notes open without a network; an Offline pill shows the state, deletes and renames evict cached copies, a note removed elsewhere closes itself, and logging out clears the browser caches.
- **Quick capture** — the sidebar field appends a timestamped bullet to today's note (`Journal/YYYY-MM-DD.md`) and keeps focus for the next thought; captures made offline are queued in the browser and sent when the connection returns. `POST /api/today` and `POST /api/capture` do the same over HTTP.
- **Trash** — deletes move to a trash panel; restore an entry to its original path or delete it (or the whole bin) permanently.
- **Attachments** — upload from the UI or API; a panel lists them with image previews, sizes, insert/copy-link/delete, dropping any file into a note uploads and links it, and clicking an image opens it full size.

![nonote](docs/desktop.png)

![live preview](docs/live-preview.png)

> Status: v0.1.0, early. Single-user, one vault per process. See [Security model](#security-model).

## Download

Prebuilt binaries for Linux (static), Windows and macOS are attached to each [release](https://github.com/itsyujay/nonote/releases). Unpack the archive and run `./nonote --help`.

## Quick start

Build (Rust 1.85+; Node 22+ only for the bundled UI):

```bash
cargo build --release
```

Create a vault and run it:

```bash
./target/release/nonote init ~/notes --encrypt
NONOTE_PASSPHRASE='your passphrase' ./target/release/nonote serve ~/notes --port 3032
```

Open <http://127.0.0.1:3032>. Without `NONOTE_PASSPHRASE`, the server starts locked and the web UI asks for the passphrase.

`init` also writes the MCP token to `<vault>/.nonote/mcp-token.txt`.

### Docker

```bash
docker build -t nonote .
docker run --rm -v "$HOME/notes:/data" nonote init /data --encrypt --passphrase 'your passphrase'
docker run --rm -p 3032:3032 -v "$HOME/notes:/data" \
  -e NONOTE_PASSPHRASE='your passphrase' nonote serve /data --host 0.0.0.0
```

Or use `docker-compose.yml` after creating the vault once.

## CLI

```text
nonote init <root> [--encrypt] [--passphrase <pass>] [--auth pass|none]
nonote serve <root> [--host 127.0.0.1] [--port 3032] [--passphrase <pass>]
nonote space-add <root> <name> <path> [--encrypt] [--read-only] [--passphrase <pass>]
nonote space-list <root>
nonote hash <passphrase>
nonote token <root>
```

`--auth none` is for running behind Cloudflare Access, Tailscale, or another authenticating proxy. An encrypted vault still needs the passphrase once (or `NONOTE_PASSPHRASE`).

## Storage layout

```text
vault/
  index.md
  inbox/
  projects/
    demo.md
  attachments/
  .nonote/
    config.toml
    mcp-token.txt
    tmp/
    trash/
```

- Notes are UTF-8 Markdown; folders are real directories.
- Deletes move items to `.nonote/trash/` instead of removing them.
- Writes are atomic (temp file + rename).
- Hidden folders, `.git` and `.nonote` are excluded from the tree.
- Paths are normalized and checked against the vault root (including symlink escapes).

## Spaces

A vault can expose several folders as top-level spaces:

```bash
nonote init ~/notes --encrypt
nonote space-add ~/notes memory ~/memory
```

API and MCP paths are prefixed with the space name: `notes/index.md`, `memory/00-core/rules.md`. With a single space the prefix is optional, so existing paths keep working. The web UI shows a space switcher and remembers the last one.

Each space can be `encrypted` and/or `read_only`. A common setup is an encrypted personal space plus a plaintext shared-memory folder that other tools and agents edit directly. A `read_only` space is visible but rejects writes.

Note: once a space is encrypted, write to it through the HTTP API or MCP — not by dropping plaintext files into the folder.

## Encryption model

Encryption is **at rest**, not end-to-end:

- A vault passphrase is stretched with Argon2id into a 256-bit key.
- Each note and attachment in an encrypted space is encrypted with ChaCha20-Poly1305.
- The associated data is the space-relative path, so ciphertext cannot be swapped between files.
- The key lives in memory only while the vault is unlocked; it is never written to disk.
- Spaces with `encrypted = false` stay plaintext (useful for a shared memory folder agents edit directly).
- File and folder **names are not encrypted** — only contents. Do not put secrets in file names.
- While unlocked, the HTTP API, search, and MCP expose plaintext to authenticated clients. This is what lets agents work; it does not protect against a compromised running server.

Losing the passphrase means losing the contents. Back up the vault folder and keep the passphrase separately.

## MCP

The server exposes a Streamable HTTP MCP endpoint at `/mcp`:

```bash
curl -s http://127.0.0.1:3032/mcp \
  -H "Authorization: Bearer $(cat ~/notes/.nonote/mcp-token.txt)" \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
```

Tools:

| Tool | Purpose |
|---|---|
| `list_tree` | Folder tree as JSON |
| `read_note` | Read a Markdown note |
| `write_note` | Create or overwrite a note |
| `append_note` | Append Markdown to a note (creates it if missing) |
| `edit_note` | Replace an exact substring; fails when ambiguous |
| `search_notes` | Search paths and content |
| `move_path` | Move or rename a note/folder |
| `create_folder` | Create a folder |
| `delete_path` | Move a note or folder to the trash |
| `list_attachments` | List uploaded files |
| `list_trash` | List trashed entries |
| `restore_trash` | Restore an entry to its original path |

A logged-in session cookie is also accepted, which is handy for browser-based MCP clients.

## HTTP API

| Method | Path | Purpose |
|---|---|---|
| `GET` | `/api/status` | Version, lock state, note count |
| `POST` | `/api/login` | Log in or unlock (`{"passphrase": "..."}`) |
| `GET` | `/api/tree` | Folder tree |
| `GET` | `/api/note?path=...` | Read a note (`notes/index.md`, `memory/...`) |
| `PUT` | `/api/note` | Write a note (`{"path","content"}`) |
| `GET` | `/api/search?q=...` | Search |
| `GET` | `/api/backlinks?path=...` | Notes linking to a note |
| `GET` | `/api/meta?path=...` | mtime, size and vault revision for change detection |
| `POST` | `/api/append` | Append `{"path","text"}` |
| `POST` | `/api/edit` | Replace `{"path","old","new","all"}` |
| `POST` | `/api/mkdir` | Create a folder |
| `POST` | `/api/move` | Move/rename |
| `POST` | `/api/delete` | Move to trash |
| `GET` | `/api/trash` | List trashed entries |
| `POST` | `/api/restore` | Restore by trash entry name |
| `POST` | `/api/purge` | Delete a trash entry forever |
| `POST` | `/api/today` | Open (create if missing) today's daily note |
| `POST` | `/api/capture` | Append `{"text"}` to today's note |
| `POST` | `/api/upload` | Multipart upload (`file`) |
| `GET` | `/files/<path>` | Download an attachment |
| `POST` | `/capture` | PWA share target (`title`, `text`, `url`) |

### Editor

The editor is self-built: `web/src/next/` contains the block parser, inline renderer, serializer and a contenteditable view. Its lazy chunk is **7.2 KB gzip**; there is no CodeMirror, ProseMirror or Lexical dependency. It handles headings, paragraphs, bullet/ordered lists (auto-numbered), tasks, quotes, fenced code, horizontal rules, tables, images and YAML frontmatter (shown as a Properties block and preserved verbatim), with Enter/Shift+Enter split, Backspace merge, task toggling, document-level undo/redo, Tab/Shift-Tab list indent, table add/delete row and column, Tab and Enter movement between table cells, cross-block arrow navigation, image paste/drop upload, clickable Markdown and `[[wiki]]` links (including across spaces), debounced save and IME composition guard.

Selection across blocks is handled by the editor itself (browsers misbehave when a selection spans several contenteditable roots): Ctrl+A selects the current block, a second Ctrl+A selects the whole document, and copy/cut/paste/tab-type work on the selection as Markdown. The source-mode toggle remains for edge cases.

### Read-only pages

Every note has a server-rendered, JavaScript-free read view:

```text
GET /p/<space>/<path>          # e.g. /p/memory/10-projects/demo/DEPLOY.md
GET /api/render?path=...       # JSON { title, html }
```

The read view uses `pulldown-cmark` (tables, task lists, strikethrough, footnotes) and escapes raw HTML, so clipped pages cannot inject scripts. It sits behind the same auth / Cloudflare Access as the app.

![read-only page](docs/read-only-page.png)

## Development

```bash
# UI
cd web
npm install
npm run build        # writes web/dist, embedded by rust-embed

# backend
cargo test
cargo run -- init /tmp/nonote-dev --auth none --passphrase dev-only
cargo run -- serve /tmp/nonote-dev --port 3032
```

For UI work with hot reload, run `npm run dev` in `web/` and point the Vite proxy at a running nonote server on port 3032.

## Performance

Measured on 10,000 notes (WSL Ubuntu, release build, localhost):

| Metric | Result |
|---|---|
| Startup to ready | 233 ms |
| Page shell | 0.44 ms avg |
| Note fetch | 0.32 ms avg |
| Search (unique token) | 1.07 ms avg |
| Search (common word) | 8.18 ms avg, 11.6 ms p95 |
| Search (CJK) | 7.62 ms avg, 11.2 ms p95 |
| Resident memory | ~11 MB |
| Windows binary | 3.8 MB |
| Initial JS | 33.5 KB gzip |
| Self-built editor chunk (lazy) | 7.2 KB gzip |

The Rust read-only renderer (`pulldown-cmark`) turns **1 MB of Markdown into HTML in 7.47 ms** (about 134 MB/s, release build, 20 runs).

### Budgets

`scripts/perf-budget.mjs` enforces the following in CI:

| Item | Budget | Current |
|---|---|---|
| Initial JS (gzip) | 36 KB | 33.5 KB |
| Self-built editor (gzip) | 12 KB | 7.2 KB |
| CSS (gzip) | 8 KB | 3.2 KB |
| Binary | 6 MB | 3.8 MB |

Run it yourself after a build:

```bash
node scripts/perf-budget.mjs target/release/nonote
```

## Windows build without the MSVC SDK

If Visual Studio lacks the Windows SDK libs, build with the GNU host toolchain and Zig as the linker:

```bash
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
rustup target add x86_64-pc-windows-gnu
# zig on PATH, plus cargo-zigbuild
rustup run stable-x86_64-pc-windows-gnu cargo zigbuild --release --target x86_64-pc-windows-gnu
```

The binary lands in `target/x86_64-pc-windows-gnu/release/nonote.exe`.

## Security model

- Single-user. Sessions are random 256-bit tokens held in memory and expire after 30 days; restarting the server logs everyone out.
- The MCP token is a bearer credential with full vault access. Treat it like a root credential.
- `--auth none` is only safe behind a trusted proxy or on a trusted LAN.
- No CSRF tokens; the session cookie is `SameSite=Lax`, and the API requires JSON or a bearer token. Put nonote behind HTTPS in any public deployment.
- No rate limiting yet. Add a reverse proxy for public exposure.

## License

MIT. See [LICENSE](LICENSE).
