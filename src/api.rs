use crate::auth;
use crate::error::AppError;
use crate::state::AppState;
use crate::vault::Node;
use axum::extract::{Form, Multipart, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(RustEmbed)]
#[folder = "web/dist/"]
struct Assets;

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/api/status", get(status))
        .route("/api/whoami", get(whoami))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/unlock", post(unlock))
        .route("/api/tree", get(tree))
        .route("/api/note", get(get_note).put(put_note))
        .route("/api/mkdir", post(mkdir))
        .route("/api/move", post(move_path))
        .route("/api/delete", post(delete_path))
        .route("/api/trash", get(list_trash))
        .route("/api/restore", post(restore_trash))
        .route("/api/purge", post(purge_trash))
        .route("/api/today", post(today_note))
        .route("/api/capture", post(capture_text))
        .route("/api/search", get(search))
        .route("/api/meta", get(note_meta))
        .route("/api/append", post(append_note))
        .route("/api/edit", post(edit_note))
        .route("/api/backlinks", get(backlinks))
        .route("/api/render", get(render_note))
        .route("/api/upload", post(upload))
        .route("/api/attachments", get(attachments))
        .route("/api/{*rest}", any(api_not_found))
        .route("/files/{*path}", get(file))
        .route("/p/{*path}", get(read_page))
        .route("/mcp", post(crate::mcp::handle))
        .route("/capture", post(capture))
        .fallback(get(static_handler))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        .layer(tower_http::compression::CompressionLayer::new())
        .with_state(state)
}

async fn auth_middleware(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let public = matches!(
        path,
        "/api/status" | "/api/login" | "/api/unlock" | "/api/whoami" | "/mcp"
    );
    let needs_auth = path.starts_with("/api/")
        || path.starts_with("/files/")
        || path.starts_with("/p/")
        || path == "/capture";
    if public || !needs_auth || state.cfg.auth == "none" {
        return next.run(req).await;
    }
    if auth::session_valid(&state, req.headers()) {
        next.run(req).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "login required" })),
        )
            .into_response()
    }
}

async fn api_not_found() -> Response {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response()
}

async fn status(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({
        "name": "nonote",
        "version": env!("CARGO_PKG_VERSION"),
        "encrypted": state.cfg.encrypted,
        "locked": state.vault.is_locked(),
        "auth": state.cfg.auth,
        "notes": state.search.read().unwrap().len(),
        "spaces": state.vault.space_meta(),
        "default_note": state.vault.default_note(),
        "uptime_secs": state.started.elapsed().as_secs(),
    }))
}

async fn whoami(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Json<Value> {
    let t = auth::token_from_headers(&headers);
    Json(json!({
        "has_token": t.is_some(),
        "token_len": t.as_ref().map(|s| s.len()),
        "cfg_len": state.cfg.mcp_token.len(),
        "matches": t.as_deref() == Some(state.cfg.mcp_token.as_str()),
    }))
}

#[derive(Deserialize)]
struct PassReq {
    passphrase: String,
}

async fn login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PassReq>,
) -> Result<Response, AppError> {
    if state.cfg.encrypted {
        state.vault.unlock(&req.passphrase, &state.cfg)?;
        state.reindex();
    } else if state.cfg.auth == "password" {
        let hash = state
            .cfg
            .pass_hash
            .as_ref()
            .ok_or_else(|| AppError::BadRequest("vault has no pass hash".into()))?;
        if !crate::crypto::verify_pass(hash, &req.passphrase) {
            return Err(AppError::Unauthorized("wrong passphrase".into()));
        }
    }
    let token = auth::create_session(&state);
    let mut res = Json(json!({ "ok": true })).into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&auth::session_cookie(&token))
            .map_err(|e| AppError::Internal(e.to_string()))?,
    );
    Ok(res)
}

async fn unlock(
    State(state): State<Arc<AppState>>,
    Json(req): Json<PassReq>,
) -> Result<Response, AppError> {
    state.vault.unlock(&req.passphrase, &state.cfg)?;
    state.reindex();
    let token = auth::create_session(&state);
    let mut res = Json(json!({ "ok": true })).into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&auth::session_cookie(&token))
            .map_err(|e| AppError::Internal(e.to_string()))?,
    );
    Ok(res)
}

async fn logout(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    auth::destroy_session(&state, &headers);
    let mut res = Json(json!({ "ok": true })).into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&auth::clear_cookie()).unwrap(),
    );
    res
}

async fn tree(State(state): State<Arc<AppState>>) -> Result<Json<Vec<Node>>, AppError> {
    Ok(Json(state.vault.tree()?))
}

#[derive(Deserialize)]
struct PathQuery {
    path: String,
}

async fn get_note(
    State(state): State<Arc<AppState>>,
    Query(q): Query<PathQuery>,
) -> Result<Json<Value>, AppError> {
    let path = state.vault.canonical_path(&q.path)?;
    let content = state.vault.read_note(&path)?;
    Ok(Json(json!({
        "path": path,
        "content": content,
        "mtime": state.vault.mtime(&path),
    })))
}

#[derive(Deserialize)]
struct NoteBody {
    path: String,
    content: String,
    #[serde(default)]
    base_mtime: Option<u64>,
}

async fn put_note(
    State(state): State<Arc<AppState>>,
    Json(body): Json<NoteBody>,
) -> Result<Json<Value>, AppError> {
    if let Some(base) = body.base_mtime {
        if let Some(current) = state.vault.mtime(&body.path) {
            if current != base {
                return Err(AppError::Conflict("note changed on the server".into()));
            }
        }
    }
    state.vault.write_note(&body.path, &body.content)?;
    state.reindex();
    Ok(Json(
        json!({ "ok": true, "mtime": state.vault.mtime(&body.path) }),
    ))
}

#[derive(Deserialize)]
struct PathBody {
    path: String,
}

async fn mkdir(
    State(state): State<Arc<AppState>>,
    Json(body): Json<PathBody>,
) -> Result<Json<Value>, AppError> {
    state.vault.mkdir(&body.path)?;
    state.reindex();
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct MoveBody {
    from: String,
    to: String,
}

async fn move_path(
    State(state): State<Arc<AppState>>,
    Json(body): Json<MoveBody>,
) -> Result<Json<Value>, AppError> {
    state.vault.move_path(&body.from, &body.to)?;
    state.reindex();
    Ok(Json(json!({ "ok": true })))
}

async fn delete_path(
    State(state): State<Arc<AppState>>,
    Json(body): Json<PathBody>,
) -> Result<Json<Value>, AppError> {
    state.vault.delete(&body.path)?;
    state.reindex();
    Ok(Json(json!({ "ok": true })))
}

async fn list_trash(State(state): State<Arc<AppState>>) -> Result<Json<Value>, AppError> {
    Ok(Json(json!(state.vault.list_trash()?)))
}

#[derive(Deserialize)]
struct TrashBody {
    name: String,
}

async fn restore_trash(
    State(state): State<Arc<AppState>>,
    Json(body): Json<TrashBody>,
) -> Result<Json<Value>, AppError> {
    let path = state.vault.restore_trash(&body.name)?;
    state.reindex();
    Ok(Json(json!({ "ok": true, "path": path })))
}

async fn purge_trash(
    State(state): State<Arc<AppState>>,
    Json(body): Json<TrashBody>,
) -> Result<Json<Value>, AppError> {
    state.vault.purge_trash(&body.name)?;
    Ok(Json(json!({ "ok": true })))
}

fn ensure_today(state: &AppState) -> Result<String, AppError> {
    let space = state
        .vault
        .daily_space_name()
        .ok_or_else(|| AppError::BadRequest("no writable space".into()))?;
    let date = chrono::Local::now().format("%Y-%m-%d");
    let path = format!("{space}/Journal/{date}.md");
    match state.vault.read_note(&path) {
        Ok(_) => {}
        Err(AppError::NotFound(_)) => {
            state.vault.write_note(&path, &format!("# {date}\n"))?;
            state.reindex();
        }
        Err(e) => return Err(e),
    }
    Ok(path)
}

async fn today_note(State(state): State<Arc<AppState>>) -> Result<Json<Value>, AppError> {
    let path = ensure_today(&state)?;
    Ok(Json(json!({ "path": path })))
}

#[derive(Deserialize)]
struct CaptureTextBody {
    text: String,
}

async fn capture_text(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CaptureTextBody>,
) -> Result<Json<Value>, AppError> {
    let path = ensure_today(&state)?;
    let time = chrono::Local::now().format("%H:%M");
    let block = body
        .text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| format!("- {time} {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    if block.is_empty() {
        return Err(AppError::BadRequest("text is required".into()));
    }
    state.vault.append_block(&path, &block)?;
    state.reindex();
    Ok(Json(json!({ "ok": true, "path": path })))
}

#[derive(Deserialize)]
struct MetaQuery {
    path: String,
}

async fn note_meta(
    State(state): State<Arc<AppState>>,
    Query(q): Query<MetaQuery>,
) -> Result<Json<Value>, AppError> {
    let (mtime, size) = state.vault.stamp(&q.path)?;
    Ok(Json(json!({
        "path": q.path,
        "mtime": mtime,
        "size": size,
        "rev": state.revision()
    })))
}

#[derive(Deserialize)]
struct AppendBody {
    path: String,
    text: String,
}

async fn append_note(
    State(state): State<Arc<AppState>>,
    Json(body): Json<AppendBody>,
) -> Result<Json<Value>, AppError> {
    state.vault.append_block(&body.path, &body.text)?;
    state.reindex();
    Ok(Json(json!({ "ok": true, "path": body.path })))
}

#[derive(Deserialize)]
struct EditBody {
    path: String,
    old: String,
    new: String,
    #[serde(default)]
    all: bool,
}

async fn edit_note(
    State(state): State<Arc<AppState>>,
    Json(body): Json<EditBody>,
) -> Result<Json<Value>, AppError> {
    let count = state
        .vault
        .replace_in_note(&body.path, &body.old, &body.new, body.all)?;
    state.reindex();
    Ok(Json(json!({ "ok": true, "path": body.path, "replacements": count })))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hash_link_targets(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = content;
    while let Some(pos) = rest.find("#/note/") {
        rest = &rest[pos + 7..];
        let end = rest
            .find(|c: char| {
                c.is_whitespace() || matches!(c, ')' | '"' | '\'' | '<' | '>' | ']')
            })
            .unwrap_or(rest.len());
        out.push(percent_decode(&rest[..end]).to_lowercase());
        rest = &rest[end..];
    }
    out
}

async fn backlinks(
    State(state): State<Arc<AppState>>,
    Query(q): Query<MetaQuery>,
) -> Result<Json<Value>, AppError> {
    let target = q.path.trim().trim_start_matches('/').to_string();
    let target_inner = target.trim_end_matches(".md").to_lowercase();
    let stem = target_inner.rsplit('/').next().unwrap_or("").to_string();
    let needles = [
        format!("[[{stem}]]"),
        format!("[[{stem}|"),
        format!("[[{target_inner}]]"),
        format!("[[{target_inner}|"),
    ];
    let mut out: Vec<(String, String)> = Vec::new();
    for (path, content) in state.vault.all_notes()? {
        if path == target {
            continue;
        }
        let lower = content.to_lowercase();
        let mut hit = needles.iter().any(|n| lower.contains(n));
        if !hit {
            hit = hash_link_targets(&content)
                .iter()
                .any(|t| t == &target.to_lowercase());
        }
        if hit {
            let title = content
                .lines()
                .find_map(|l| l.strip_prefix("# ").map(|s| s.trim().to_string()))
                .unwrap_or_else(|| {
                    path.rsplit('/')
                        .next()
                        .unwrap_or(&path)
                        .trim_end_matches(".md")
                        .to_string()
                });
            out.push((path, title));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    let list: Vec<Value> = out
        .into_iter()
        .map(|(path, title)| json!({ "path": path, "title": title }))
        .collect();
    Ok(Json(json!(list)))
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    #[serde(default)]
    limit: Option<usize>,
}

async fn search(State(state): State<Arc<AppState>>, Query(q): Query<SearchQuery>) -> Json<Value> {
    if state.vault.is_locked() {
        return Json(json!({ "hits": [], "locked": true }));
    }
    let hits = state
        .search
        .read()
        .unwrap()
        .search(&q.q, q.limit.unwrap_or(30).min(100));
    Json(json!({ "hits": hits }))
}

async fn render_note(
    State(state): State<Arc<AppState>>,
    Query(q): Query<PathQuery>,
) -> Result<Json<Value>, AppError> {
    let path = state.vault.canonical_path(&q.path)?;
    let markdown = state.vault.read_note(&path)?;
    Ok(Json(json!({
        "path": path,
        "title": crate::render::first_heading(&markdown),
        "html": crate::render::render(&markdown),
    })))
}

async fn upload(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Result<Json<Value>, AppError> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("upload failed: {e}")))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let filename = field.file_name().unwrap_or("file").to_string();
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::BadRequest(format!("upload failed: {e}")))?;
        let rel = state.vault.save_attachment(&filename, &bytes)?;
        return Ok(Json(json!({ "path": rel, "url": format!("/files/{rel}") })));
    }
    Err(AppError::BadRequest("missing file field".into()))
}

async fn attachments(State(state): State<Arc<AppState>>) -> Result<Json<Value>, AppError> {
    let list = state.vault.list_attachments()?;
    let items: Vec<Value> = list
        .into_iter()
        .map(|n| {
            let (mtime, size) = state.vault.stamp(&n.path).unwrap_or((0, 0));
            json!({ "name": n.name, "path": n.path, "size": size, "mtime": mtime })
        })
        .collect();
    Ok(Json(json!(items)))
}

async fn file(
    State(state): State<Arc<AppState>>,
    AxumPath(path): AxumPath<String>,
) -> Result<Response, AppError> {
    let rel = state.vault.canonical_path(&path)?;
    let bytes = state.vault.read_bytes(&rel)?;
    let mime = mime_guess::from_path(&rel).first_or_octet_stream();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime.as_ref()).map_err(|e| AppError::Internal(e.to_string()))?,
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    Ok((headers, bytes).into_response())
}

async fn read_page(
    State(state): State<Arc<AppState>>,
    AxumPath(path): AxumPath<String>,
) -> Result<Html<String>, AppError> {
    let rel = state.vault.canonical_path(&path)?;
    let markdown = state.vault.read_note(&rel)?;
    let body = crate::render::render(&markdown);
    let title = crate::render::first_heading(&markdown).unwrap_or_else(|| rel.clone());
    Ok(Html(read_only_page(&title, &body)))
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn read_only_page(title: &str, body: &str) -> String {
    let title = escape_html(title);
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>{title}</title>
<style>
:root {{ color-scheme: light dark; --bg:#fff; --panel:#fafafa; --text:#000; --muted:#666; --border:#eaeaea; --code:#f7f7f7; }}
@media (prefers-color-scheme: dark) {{ :root {{ --bg:#000; --panel:#0a0a0a; --text:#fff; --muted:#a1a1a1; --border:#262626; --code:#111; }} }}
* {{ box-sizing: border-box; }}
body {{ margin:0; background:var(--bg); color:var(--text); font:16px/1.75 Inter,"Segoe UI","PingFang SC","Microsoft YaHei",system-ui,sans-serif; }}
header {{ border-bottom:1px solid var(--border); padding:14px 24px; }}
header a {{ color:var(--text); text-decoration:none; font-weight:650; letter-spacing:-.04em; }}
main {{ max-width:760px; margin:0 auto; padding:48px 24px 96px; }}
h1,h2,h3 {{ line-height:1.25; letter-spacing:-.02em; }}
h1 {{ font-size:2em; }}
a {{ color:var(--text); text-decoration:underline; text-decoration-color:var(--muted); }}
code {{ font-family:ui-monospace,Consolas,monospace; font-size:.88em; background:var(--code); padding:1px 4px; border-radius:4px; }}
pre {{ background:var(--code); border:1px solid var(--border); border-radius:9px; padding:16px; overflow:auto; }}
pre code {{ background:transparent; padding:0; }}
blockquote {{ margin:1em 0; padding-left:16px; border-left:2px solid var(--border); color:var(--muted); }}
table {{ border-collapse:collapse; width:100%; margin:1em 0; }}
th,td {{ border:1px solid var(--border); padding:8px 12px; text-align:left; }}
th {{ background:var(--panel); }}
img {{ max-width:100%; border-radius:8px; }}
li.task-list-item {{ list-style:none; }}
li:has(> input[type=checkbox]) {{ list-style:none; }}
input[type=checkbox] {{ margin-right:8px; }}
</style>
</head>
<body>
<header><a href="/">NoNote</a></header>
<main>{body}</main>
</body>
</html>"#
    )
}

#[derive(Deserialize)]
struct CaptureForm {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

async fn capture(
    State(state): State<Arc<AppState>>,
    Form(form): Form<CaptureForm>,
) -> Result<Redirect, AppError> {
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    let path = match state.vault.writable_space_name() {
        Some(space) if state.vault.multihost() => format!("{space}/inbox/{stamp}.md"),
        _ => format!("inbox/{stamp}.md"),
    };
    let title = form
        .title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("随手记 {stamp}"));
    let mut content = format!("# {}\n\n", title.trim());
    if let Some(text) = form.text.filter(|s| !s.trim().is_empty()) {
        content.push_str(text.trim());
        content.push_str("\n\n");
    }
    if let Some(url) = form.url.filter(|s| !s.trim().is_empty()) {
        content.push_str(url.trim());
        content.push('\n');
    }
    state.vault.write_note(&path, &content)?;
    state.reindex();
    let encoded = utf8_percent_encode(&path, NON_ALPHANUMERIC).to_string();
    Ok(Redirect::to(&format!("/#/note/{encoded}")))
}

async fn static_handler(uri: Uri) -> Response {
    let raw = uri.path().trim_start_matches('/');
    let first = raw.split('/').next().unwrap_or("");
    if first == "notes" || first == "memory" {
        return Redirect::permanent("/").into_response();
    }
    let path = if raw.is_empty() { "index.html" } else { raw };
    if let Some(f) = Assets::get(path) {
        return asset_response(path, f.data.into_owned());
    }
    match Assets::get("index.html") {
        Some(f) => asset_response("index.html", f.data.into_owned()),
        None => (StatusCode::NOT_FOUND, "UI not built").into_response(),
    }
}

fn asset_response(path: &str, data: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else if path == "index.html" || path == "sw.js" {
        "no-cache"
    } else {
        "public, max-age=3600"
    };
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime.as_ref())
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    (headers, data).into_response()
}
