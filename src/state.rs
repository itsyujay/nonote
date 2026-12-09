use crate::config::Config;
use crate::search::SearchIndex;
use crate::vault::Vault;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

pub struct AppState {
    pub vault: Arc<Vault>,
    pub cfg: Arc<Config>,
    pub search: Arc<RwLock<SearchIndex>>,
    pub sessions: Arc<RwLock<HashMap<String, Instant>>>,
    pub started: Instant,
    /// Bumped on every write; clients compare it to notice external changes.
    pub rev: Arc<AtomicU64>,
}

impl AppState {
    pub fn reindex(&self) {
        if self.vault.is_locked() {
            return;
        }
        if let Ok(mut idx) = self.search.write() {
            let _ = idx.rebuild(&self.vault);
        }
        self.rev.fetch_add(1, Ordering::Relaxed);
    }

    pub fn revision(&self) -> u64 {
        self.rev.load(Ordering::Relaxed)
    }
}
