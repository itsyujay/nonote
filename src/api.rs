use crate::auth;
use crate::error::AppError;
use crate::state::AppState;
use crate::vault::Node;
use axum::extract::{Form, Multipart, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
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
        .route("/api/search", get(search))
        .route("/api/upload", post(upload))
        .route("/api/attachments", get(attachments))
        .route("/api/{*rest}", any(api_not_found))
        .route("/files/{*path}", get(file))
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
    let needs_auth = path.starts_with("/api/") || path.starts_with("/files/") || path == "/capture";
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
}

async fn put_note(
    State(state): State<Arc<AppState>>,
    Json(body): Json<NoteBody>,
) -> Result<Json<Value>, AppError> {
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

async fn attachments(State(state): State<Arc<AppState>>) -> Result<Json<Vec<Node>>, AppError> {
    Ok(Json(state.vault.list_attachments()?))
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
    } else if path == "index.html" {
        "no-cache"
    } else {
        "public, max-age=3600"
    };
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime.as_ref()).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    (headers, data).into_response()
}
