use crate::auth;
use crate::state::AppState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;

pub async fn handle(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<Value>,
) -> Response {
    if !auth::session_valid(&state, &headers) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "jsonrpc": "2.0",
                "id": req.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32001, "message": "unauthorized" }
            })),
        )
            .into_response();
    }

    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    if id.is_null() {
        return StatusCode::ACCEPTED.into_response();
    }

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or("2025-06-18"),
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "nonote", "version": env!("CARGO_PKG_VERSION") }
        })),
        "tools/list" => Ok(json!({ "tools": tool_list() })),
        "tools/call" => call_tool(&state, &params),
        "ping" => Ok(json!({})),
        _ => Err((-32601, format!("method not found: {method}"))),
    };

    match result {
        Ok(value) => Json(json!({ "jsonrpc": "2.0", "id": id, "result": value })).into_response(),
        Err((code, message)) => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }))
        .into_response(),
    }
}

fn tool_list() -> Vec<Value> {
    vec![
        tool(
            "list_tree",
            "List the vault as a folder tree.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "read_note",
            "Read a markdown note by its vault-relative path.",
            json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "e.g. inbox/2026-12-09.md" } },
                "required": ["path"]
            }),
        ),
        tool(
            "write_note",
            "Create or overwrite a whole markdown note. To change part of an existing note, use edit_note or append_note instead.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
            }),
        ),
        tool(
            "append_note",
            "Append Markdown to the end of a note, creating the note when missing.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "text": { "type": "string" }
                },
                "required": ["path", "text"]
            }),
        ),
        tool(
            "edit_note",
            "Replace an exact substring of a note. old_text must match exactly once unless replace_all is true; the call fails rather than guessing.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "old_text": { "type": "string" },
                    "new_text": { "type": "string" },
                    "replace_all": { "type": "boolean", "default": false }
                },
                "required": ["path", "old_text", "new_text"]
            }),
        ),
        tool(
            "search_notes",
            "Full-text search over note paths and content.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                },
                "required": ["query"]
            }),
        ),
        tool(
            "move_path",
            "Move or rename a note or folder.",
            json!({
                "type": "object",
                "properties": { "from": { "type": "string" }, "to": { "type": "string" } },
                "required": ["from", "to"]
            }),
        ),
        tool(
            "create_folder",
            "Create a folder in the vault.",
            json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }),
        ),
        tool(
            "delete_path",
            "Move a note or folder to the vault trash (recoverable from .nonote/trash).",
            json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }),
        ),
        tool(
            "list_trash",
            "List trashed notes and folders with their original paths.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        tool(
            "restore_trash",
            "Restore a trashed entry to its original path.",
            json!({
                "type": "object",
                "properties": { "name": { "type": "string", "description": "entry name from list_trash" } },
                "required": ["name"]
            }),
        ),
        tool(
            "list_attachments",
            "List uploaded attachments.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
    ]
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": input_schema })
}

fn call_tool(state: &AppState, params: &Value) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or((-32602, "missing tool name".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let text = |body: String| json!({ "content": [{ "type": "text", "text": body }] });

    match name {
        "list_tree" => match state.vault.tree() {
            Ok(tree) => Ok(text(
                serde_json::to_string_pretty(&tree).unwrap_or_else(|_| "[]".into()),
            )),
            Err(e) => Ok(text(format!("ERROR: {e}"))),
        },
        "read_note" => {
            let path = arg_str(&args, "path")?;
            match state.vault.read_note(&path) {
                Ok(content) => Ok(text(content)),
                Err(e) => Ok(text(format!("ERROR: {e}"))),
            }
        }
        "write_note" => {
            let path = arg_str(&args, "path")?;
            let content = arg_str(&args, "content")?;
            match state.vault.write_note(&path, &content) {
                Ok(()) => {
                    state.reindex();
                    Ok(text(format!("Wrote {path}")))
                }
                Err(e) => Ok(text(format!("ERROR: {e}"))),
            }
        }
        "append_note" => {
            let path = arg_str(&args, "path")?;
            let body = arg_str(&args, "text")?;
            match state.vault.append_block(&path, &body) {
                Ok(()) => {
                    state.reindex();
                    Ok(text(format!("Appended to {path}")))
                }
                Err(e) => Ok(text(format!("ERROR: {e}"))),
            }
        }
        "edit_note" => {
            let path = arg_str(&args, "path")?;
            let old = arg_str(&args, "old_text")?;
            let new = arg_str(&args, "new_text")?;
            let all = args
                .get("replace_all")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            match state.vault.replace_in_note(&path, &old, &new, all) {
                Ok(count) => {
                    state.reindex();
                    Ok(text(format!(
                        "Edited {path} ({count} replacement(s))"
                    )))
                }
                Err(e) => Ok(text(format!("ERROR: {e}"))),
            }
        }
        "delete_path" => {
            let path = arg_str(&args, "path")?;
            match state.vault.delete(&path) {
                Ok(()) => {
                    state.reindex();
                    Ok(text(format!("Moved {path} to trash")))
                }
                Err(e) => Ok(text(format!("ERROR: {e}"))),
            }
        }
        "list_trash" => match state.vault.list_trash() {
            Ok(list) => Ok(text(
                serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".into()),
            )),
            Err(e) => Ok(text(format!("ERROR: {e}"))),
        },
        "restore_trash" => {
            let name = arg_str(&args, "name")?;
            match state.vault.restore_trash(&name) {
                Ok(path) => {
                    state.reindex();
                    Ok(text(format!("Restored {path}")))
                }
                Err(e) => Ok(text(format!("ERROR: {e}"))),
            }
        }
        "search_notes" => {
            let query = arg_str(&args, "query")?;
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(20)
                .min(100) as usize;
            if state.vault.is_locked() {
                return Ok(text("ERROR: vault is locked".into()));
            }
            let hits = state.search.read().unwrap().search(&query, limit);
            Ok(text(
                serde_json::to_string_pretty(&hits).unwrap_or_default(),
            ))
        }
        "move_path" => {
            let from = arg_str(&args, "from")?;
            let to = arg_str(&args, "to")?;
            match state.vault.move_path(&from, &to) {
                Ok(()) => {
                    state.reindex();
                    Ok(text(format!("Moved {from} -> {to}")))
                }
                Err(e) => Ok(text(format!("ERROR: {e}"))),
            }
        }
        "create_folder" => {
            let path = arg_str(&args, "path")?;
            match state.vault.mkdir(&path) {
                Ok(()) => Ok(text(format!("Created {path}"))),
                Err(e) => Ok(text(format!("ERROR: {e}"))),
            }
        }
        "list_attachments" => match state.vault.list_attachments() {
            Ok(list) => Ok(text(
                serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".into()),
            )),
            Err(e) => Ok(text(format!("ERROR: {e}"))),
        },
        _ => Err((-32602, format!("unknown tool: {name}"))),
    }
}

fn arg_str(args: &Value, key: &str) -> Result<String, (i32, String)> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or((-32602, format!("missing argument: {key}")))
}
