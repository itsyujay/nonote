use crate::state::AppState;
use axum::http::{header, HeaderMap};
use std::time::{Duration, Instant};

pub const COOKIE: &str = "nonote_session";
const SESSION_TTL: Duration = Duration::from_secs(30 * 24 * 3600);

pub fn token_from_headers(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(rest) = value.strip_prefix("Bearer ") {
            let token = rest.trim();
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    let cookies = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in cookies.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(&format!("{COOKIE}=")) {
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

pub fn session_valid(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(token) = token_from_headers(headers) else {
        return false;
    };
    if token == state.cfg.mcp_token {
        return true;
    }
    let sessions = state.sessions.read().unwrap();
    match sessions.get(&token) {
        Some(created) => created.elapsed() < SESSION_TTL,
        None => false,
    }
}

pub fn create_session(state: &AppState) -> String {
    let token = crate::config::hex(&crate::crypto::random_bytes::<32>());
    state
        .sessions
        .write()
        .unwrap()
        .insert(token.clone(), Instant::now());
    token
}

pub fn destroy_session(state: &AppState, headers: &HeaderMap) {
    if let Some(token) = token_from_headers(headers) {
        state.sessions.write().unwrap().remove(&token);
    }
}

pub fn session_cookie(token: &str) -> String {
    format!("{COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age=2592000")
}

pub fn clear_cookie() -> String {
    format!("{COOKIE}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0")
}
