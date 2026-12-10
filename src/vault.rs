use crate::config::{Config, SpaceConfig, NONOTE_DIR};
use crate::crypto::{self, KEY_LEN};
use crate::error::AppError;
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::sync::RwLock;

const MAGIC: &[u8; 8] = b"NONOTE01";

pub struct Space {
    pub name: String,
    pub root: PathBuf,
    root_canon: PathBuf,
    pub encrypted: bool,
    pub read_only: bool,
}

pub struct Vault {
    base: PathBuf,
    spaces: Vec<Space>,
    encrypted_any: bool,
    key: RwLock<Option<[u8; KEY_LEN]>>,
}

#[derive(Serialize, Clone)]
pub struct Node {
    pub name: String,
    pub path: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<Node>>,
}

#[derive(Serialize, Clone)]
pub struct SpaceMeta {
    pub name: String,
    pub encrypted: bool,
    pub read_only: bool,
}

impl Vault {
    pub fn new(cfg: &Config, base: &Path) -> Result<Self, AppError> {
        std::fs::create_dir_all(base)?;
        std::fs::create_dir_all(base.join(NONOTE_DIR).join("tmp"))?;
        std::fs::create_dir_all(base.join(NONOTE_DIR).join("trash"))?;
        let mut spaces = Vec::new();
        for sc in &cfg.spaces {
            spaces.push(open_space(sc, base)?);
        }
        if spaces.is_empty() {
            return Err(AppError::BadRequest("no spaces configured".into()));
        }
        Ok(Self {
            base: base.to_path_buf(),
            spaces,
            encrypted_any: cfg.encrypted,
            key: RwLock::new(None),
        })
    }

    pub fn is_locked(&self) -> bool {
        self.encrypted_any && self.key.read().unwrap().is_none()
    }

    pub fn space_meta(&self) -> Vec<SpaceMeta> {
        self.spaces
            .iter()
            .map(|s| SpaceMeta {
                name: s.name.clone(),
                encrypted: s.encrypted,
                read_only: s.read_only,
            })
            .collect()
    }

    pub fn writable_space_name(&self) -> Option<String> {
        self.spaces
            .iter()
            .find(|s| !s.read_only)
            .map(|s| s.name.clone())
    }

    /// Space that holds daily notes: a writable "notes" space when present.
    pub fn daily_space_name(&self) -> Option<String> {
        self.spaces
            .iter()
            .find(|s| !s.read_only && s.name == "notes")
            .or_else(|| self.spaces.iter().find(|s| !s.read_only))
            .map(|s| s.name.clone())
    }

    pub fn default_note(&self) -> Option<String> {
        self.first_note()
    }

    pub fn multihost(&self) -> bool {
        self.spaces.len() > 1
    }

    pub fn unlock(&self, passphrase: &str, cfg: &Config) -> Result<(), AppError> {
        if !cfg.encrypted {
            return Ok(());
        }
        let salt = cfg.salt_bytes()?;
        let key = crypto::derive_key(passphrase, &salt)?;
        let check = cfg
            .check
            .as_ref()
            .ok_or_else(|| AppError::BadRequest("vault check missing".into()))?;
        let blob = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, check)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        crypto::decrypt(&key, &blob, b"nonote:check")?;
        *self.key.write().unwrap() = Some(key);
        Ok(())
    }

    fn key(&self) -> Result<[u8; KEY_LEN], AppError> {
        self.key
            .read()
            .unwrap()
            .ok_or_else(|| AppError::Locked("vault is locked".into()))
    }

    fn split(&self, input: &str) -> Result<(usize, String), AppError> {
        let raw = input.trim().trim_start_matches('/');
        if raw.is_empty() {
            return Err(AppError::BadRequest("path is required".into()));
        }
        let (head, rest) = match raw.split_once('/') {
            Some((h, r)) => (h, r),
            None => (raw, ""),
        };
        if let Some(idx) = self.spaces.iter().position(|s| s.name == head) {
            return Ok((idx, self.spaces[idx].normalize_rel(rest)?));
        }
        if self.spaces.len() == 1 {
            return Ok((0, self.spaces[0].normalize_rel(raw)?));
        }
        Err(AppError::BadRequest(format!(
            "unknown space '{head}'; prefix paths with a space name"
        )))
    }

    pub fn abs(&self, rel: &str) -> Result<PathBuf, AppError> {
        let (idx, inner) = self.split(rel)?;
        let s = &self.spaces[idx];
        Ok(if inner.is_empty() {
            s.root.clone()
        } else {
            s.root
                .join(inner.replace('/', std::path::MAIN_SEPARATOR_STR))
        })
    }

    pub fn canonical_path(&self, input: &str) -> Result<String, AppError> {
        let (idx, inner) = self.split(input)?;
        if self.multihost() {
            Ok(format!("{}/{}", self.spaces[idx].name, inner))
        } else {
            Ok(inner)
        }
    }

    fn abs_existing(&self, rel: &str) -> Result<(usize, PathBuf), AppError> {
        let (idx, _) = self.split(rel)?;
        let p = self.abs(rel)?;
        let canon = std::fs::canonicalize(&p)?;
        if !canon.starts_with(&self.spaces[idx].root_canon) {
            return Err(AppError::BadRequest("path escapes the space".into()));
        }
        Ok((idx, canon))
    }

    fn read_inner(&self, idx: usize, inner: &str) -> Result<Vec<u8>, AppError> {
        let s = &self.spaces[idx];
        let p = if inner.is_empty() {
            s.root.clone()
        } else {
            s.root
                .join(inner.replace('/', std::path::MAIN_SEPARATOR_STR))
        };
        let canon = std::fs::canonicalize(&p)?;
        if !canon.starts_with(&s.root_canon) {
            return Err(AppError::BadRequest("path escapes the space".into()));
        }
        let blob = std::fs::read(canon)?;
        if s.encrypted {
            crypto::decrypt(&self.key()?, &blob, inner.as_bytes())
        } else {
            Ok(blob)
        }
    }

    pub fn read_bytes(&self, rel: &str) -> Result<Vec<u8>, AppError> {
        let (idx, inner) = self.split(rel)?;
        self.read_inner(idx, &inner)
    }

    pub fn write_bytes(&self, rel: &str, data: &[u8]) -> Result<(), AppError> {
        let (idx, inner) = self.split(rel)?;
        if inner.is_empty() {
            return Err(AppError::BadRequest("path is required".into()));
        }
        let s = &self.spaces[idx];
        if s.read_only {
            return Err(AppError::BadRequest(format!(
                "space is read-only: {}",
                s.name
            )));
        }
        let dest = s
            .root
            .join(inner.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::Internal(format!("mkdir {parent:?}: {e}")))?;
            let canon_parent = std::fs::canonicalize(parent)?;
            if !canon_parent.starts_with(&s.root_canon) {
                return Err(AppError::BadRequest("path escapes the space".into()));
            }
        }
        let payload = if s.encrypted {
            crypto::encrypt(&self.key()?, data, inner.as_bytes())
        } else {
            data.to_vec()
        };
        let tmp = self.base.join(NONOTE_DIR).join("tmp").join(format!(
            "{}-{}",
            std::process::id(),
            crate::config::hex(&crypto::random_bytes::<8>())
        ));
        std::fs::write(&tmp, payload).map_err(|e| AppError::Internal(format!("write tmp: {e}")))?;
        if dest.exists() {
            std::fs::remove_file(&dest)
                .map_err(|e| AppError::Internal(format!("remove {dest:?}: {e}")))?;
        }
        std::fs::rename(&tmp, &dest)
            .map_err(|e| AppError::Internal(format!("rename to {dest:?}: {e}")))?;
        Ok(())
    }

    pub fn read_note(&self, rel: &str) -> Result<String, AppError> {
        let (_, inner) = self.split(rel)?;
        if !inner.ends_with(".md") {
            return Err(AppError::BadRequest("only .md notes are supported".into()));
        }
        let text = String::from_utf8(self.read_bytes(rel)?)
            .map_err(|_| AppError::BadRequest("note is not valid UTF-8".into()))?;
        Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
    }

    pub fn write_note(&self, rel: &str, content: &str) -> Result<(), AppError> {
        let (_, inner) = self.split(rel)?;
        if !inner.ends_with(".md") {
            return Err(AppError::BadRequest("note path must end with .md".into()));
        }
        let content = content.strip_prefix('\u{feff}').unwrap_or(content);
        self.write_bytes(rel, content.as_bytes())
    }

    /// Append a Markdown block to a note (creating it when missing).
    /// Consecutive bullet blocks are kept in one list.
    pub fn append_block(&self, rel: &str, block: &str) -> Result<(), AppError> {
        let block = block.trim_end();
        if block.trim().is_empty() {
            return Err(AppError::BadRequest("nothing to append".into()));
        }
        let mut text = match self.read_note(rel) {
            Ok(text) => text,
            Err(AppError::NotFound(_)) => String::new(),
            Err(e) => return Err(e),
        };
        while text.ends_with('\n') {
            text.pop();
        }
        if !text.is_empty() {
            let ends_bullet = text
                .rsplit('\n')
                .next()
                .map(|line| line.trim_start().starts_with("- "))
                .unwrap_or(false);
            if ends_bullet && block.starts_with("- ") {
                text.push('\n');
            } else {
                text.push_str("\n\n");
            }
        }
        text.push_str(block);
        text.push('\n');
        self.write_note(rel, &text)
    }

    /// Replace an exact substring of a note. Without `all`, the old text must
    /// match exactly once so an agent cannot silently edit the wrong place.
    pub fn replace_in_note(
        &self,
        rel: &str,
        old: &str,
        new: &str,
        all: bool,
    ) -> Result<usize, AppError> {
        if old.is_empty() {
            return Err(AppError::BadRequest("old text must not be empty".into()));
        }
        let text = self.read_note(rel)?;
        let count = text.matches(old).count();
        if count == 0 {
            return Err(AppError::NotFound("old text not found".into()));
        }
        if count > 1 && !all {
            return Err(AppError::Conflict(format!(
                "old text matches {count} times; make it unique or pass all = true"
            )));
        }
        let updated = if all {
            text.replace(old, new)
        } else {
            text.replacen(old, new, 1)
        };
        self.write_note(rel, &updated)?;
        Ok(if all { count } else { 1 })
    }

    /// (mtime_ms, size) of a stored file, for cheap change detection.
    pub fn stamp(&self, rel: &str) -> Result<(u64, u64), AppError> {
        let (idx, inner) = self.split(rel)?;
        let s = &self.spaces[idx];
        let p = s
            .root
            .join(inner.replace('/', std::path::MAIN_SEPARATOR_STR));
        let canon = std::fs::canonicalize(&p)?;
        if !canon.starts_with(&s.root_canon) {
            return Err(AppError::BadRequest("path escapes the space".into()));
        }
        let meta = std::fs::metadata(canon)?;
        let ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Ok((ms, meta.len()))
    }

    pub fn tree(&self) -> Result<Vec<Node>, AppError> {
        if !self.multihost() {
            let s = &self.spaces[0];
            return self.walk(s, &s.root, "", 0, false);
        }
        let mut out = Vec::new();
        for s in &self.spaces {
            let children = self.walk(s, &s.root, "", 0, true)?;
            out.push(Node {
                name: s.name.clone(),
                path: s.name.clone(),
                kind: "space".into(),
                children: Some(children),
            });
        }
        Ok(out)
    }

    fn walk(
        &self,
        space: &Space,
        dir: &Path,
        prefix: &str,
        depth: usize,
        with_space: bool,
    ) -> Result<Vec<Node>, AppError> {
        if depth > 24 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        for ent in entries {
            let name = ent.file_name().to_string_lossy().to_string();
            if name == NONOTE_DIR || name == ".git" || name.starts_with('.') {
                continue;
            }
            let inner = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let path = if with_space {
                format!("{}/{}", space.name, inner)
            } else {
                inner.clone()
            };
            let meta = std::fs::metadata(ent.path())?;
            if meta.is_dir() {
                let children = self.walk(space, &ent.path(), &inner, depth + 1, with_space)?;
                out.push(Node {
                    name,
                    path,
                    kind: "dir".into(),
                    children: Some(children),
                });
            } else if name.ends_with(".md") {
                out.push(Node {
                    name: name.trim_end_matches(".md").to_string(),
                    path,
                    kind: "note".into(),
                    children: None,
                });
            } else {
                out.push(Node {
                    name,
                    path,
                    kind: "file".into(),
                    children: None,
                });
            }
        }
        out.sort_by(|a, b| {
            let ad = a.kind == "dir" || a.kind == "space";
            let bd = b.kind == "dir" || b.kind == "space";
            bd.cmp(&ad)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }

    pub fn mkdir(&self, rel: &str) -> Result<(), AppError> {
        let (idx, inner) = self.split(rel)?;
        if inner.is_empty() {
            return Err(AppError::BadRequest("path is required".into()));
        }
        if self.spaces[idx].read_only {
            return Err(AppError::BadRequest("space is read-only".into()));
        }
        std::fs::create_dir_all(self.abs(rel)?)?;
        Ok(())
    }

    pub fn move_path(&self, from: &str, to: &str) -> Result<(), AppError> {
        let (fi, from_inner) = self.split(from)?;
        let (ti, to_inner) = self.split(to)?;
        if fi != ti {
            return Err(AppError::BadRequest("cannot move across spaces".into()));
        }
        if self.spaces[fi].read_only {
            return Err(AppError::BadRequest("space is read-only".into()));
        }
        let (_, src) = self.abs_existing(from)?;
        let dst = self.abs(to)?;
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if dst.exists() {
            return Err(AppError::Conflict("destination already exists".into()));
        }
        if !self.spaces[fi].encrypted {
            std::fs::rename(src, dst)?;
            return Ok(());
        }
        // Ciphertext is bound to its path, so re-encrypt under the new one.
        let space = self.spaces[fi].name.clone();
        if src.is_dir() {
            self.copy_encrypted_tree(&space, &from_inner, &to_inner, &src, &src)?;
            std::fs::remove_dir_all(&src)?;
        } else {
            let old_rel = if from_inner.is_empty() {
                space.clone()
            } else {
                format!("{space}/{from_inner}")
            };
            let new_rel = if to_inner.is_empty() {
                space.clone()
            } else {
                format!("{space}/{to_inner}")
            };
            let data = self.read_bytes(&old_rel)?;
            self.write_bytes(&new_rel, &data)?;
            std::fs::remove_file(&src)?;
        }
        Ok(())
    }

    fn copy_encrypted_tree(
        &self,
        space: &str,
        from_inner: &str,
        to_inner: &str,
        dir: &std::path::Path,
        base: &std::path::Path,
    ) -> Result<(), AppError> {
        for ent in std::fs::read_dir(dir)?.filter_map(|e| e.ok()) {
            let path = ent.path();
            let rel = path
                .strip_prefix(base)
                .map_err(|_| AppError::BadRequest("path escapes the space".into()))?
                .to_string_lossy()
                .replace('\\', "/");
            let old_inner = if from_inner.is_empty() {
                rel.clone()
            } else {
                format!("{from_inner}/{rel}")
            };
            let new_inner = if to_inner.is_empty() {
                rel.clone()
            } else {
                format!("{to_inner}/{rel}")
            };
            if path.is_dir() {
                self.copy_encrypted_tree(space, from_inner, to_inner, &path, base)?;
            } else {
                let data = self.read_bytes(&format!("{space}/{old_inner}"))?;
                self.write_bytes(&format!("{space}/{new_inner}"), &data)?;
            }
        }
        Ok(())
    }

    pub fn delete(&self, rel: &str) -> Result<(), AppError> {
        let (idx, inner) = self.split(rel)?;
        if self.spaces[idx].read_only {
            return Err(AppError::BadRequest("space is read-only".into()));
        }
        let (_, src) = self.abs_existing(rel)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".into());
        let trash_dir = self.base.join(NONOTE_DIR).join("trash");
        let entry = format!("{stamp}-{name}");
        let trash = trash_dir.join(&entry);
        std::fs::rename(src, &trash)?;
        let original = format!("{}/{}", self.spaces[idx].name, inner);
        let sidecar = trash_dir.join(format!("{entry}.restore.json"));
        let _ = std::fs::write(sidecar, serde_json::json!({ "path": original }).to_string());
        Ok(())
    }

    pub fn list_trash(&self) -> Result<Vec<serde_json::Value>, AppError> {
        let dir = self.base.join(NONOTE_DIR).join("trash");
        let mut out = Vec::new();
        if !dir.exists() {
            return Ok(out);
        }
        for ent in std::fs::read_dir(&dir)?.filter_map(|e| e.ok()) {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.ends_with(".restore.json") {
                continue;
            }
            let sidecar = dir.join(format!("{name}.restore.json"));
            let original = std::fs::read_to_string(&sidecar)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|v| v.get("path").and_then(|p| p.as_str()).map(str::to_string));
            let at = name
                .split('-')
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let is_dir = ent.file_type().map(|t| t.is_dir()).unwrap_or(false);
            out.push(serde_json::json!({
                "name": name,
                "original": original,
                "at": at,
                "kind": if is_dir { "dir" } else { "file" }
            }));
        }
        out.sort_by(|a, b| {
            b.get("at")
                .and_then(|v| v.as_u64())
                .cmp(&a.get("at").and_then(|v| v.as_u64()))
        });
        Ok(out)
    }

    pub fn restore_trash(&self, trash_name: &str) -> Result<String, AppError> {
        let dir = self.base.join(NONOTE_DIR).join("trash");
        let src = dir.join(trash_name);
        if trash_name.contains('/') || trash_name.contains('\\') || !src.exists() {
            return Err(AppError::NotFound("trash entry not found".into()));
        }
        let sidecar = dir.join(format!("{trash_name}.restore.json"));
        let meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&sidecar)?)
            .map_err(|_| AppError::BadRequest("trash entry has no original path".into()))?;
        let original = meta
            .get("path")
            .and_then(|p| p.as_str())
            .ok_or_else(|| AppError::BadRequest("trash entry has no original path".into()))?;
        let (idx, inner) = self.split(original)?;
        if self.spaces[idx].read_only {
            return Err(AppError::BadRequest("space is read-only".into()));
        }
        let dest = self.spaces[idx]
            .root
            .join(inner.replace('/', std::path::MAIN_SEPARATOR_STR));
        if dest.exists() {
            return Err(AppError::Conflict("destination already exists".into()));
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(&src, &dest)?;
        let _ = std::fs::remove_file(&sidecar);
        Ok(original.to_string())
    }

    pub fn purge_trash(&self, trash_name: &str) -> Result<(), AppError> {
        let dir = self.base.join(NONOTE_DIR).join("trash");
        if trash_name.contains('/') || trash_name.contains('\\') {
            return Err(AppError::BadRequest("invalid trash entry".into()));
        }
        let src = dir.join(trash_name);
        if !src.exists() {
            return Err(AppError::NotFound("trash entry not found".into()));
        }
        if src.is_dir() {
            std::fs::remove_dir_all(&src)?;
        } else {
            std::fs::remove_file(&src)?;
        }
        let _ = std::fs::remove_file(dir.join(format!("{trash_name}.restore.json")));
        Ok(())
    }

    pub fn all_notes(&self) -> Result<Vec<(String, String)>, AppError> {
        let mut out = Vec::new();
        let multi = self.multihost();
        for s in &self.spaces {
            self.collect_notes(s, &s.root, "", multi, &mut out)?;
        }
        Ok(out)
    }

    fn collect_notes(
        &self,
        space: &Space,
        dir: &Path,
        prefix: &str,
        with_space: bool,
        out: &mut Vec<(String, String)>,
    ) -> Result<(), AppError> {
        for ent in std::fs::read_dir(dir)?.filter_map(|e| e.ok()) {
            let name = ent.file_name().to_string_lossy().to_string();
            if name == NONOTE_DIR || name == ".git" || name.starts_with('.') {
                continue;
            }
            let inner = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let meta = std::fs::metadata(ent.path())?;
            if meta.is_dir() {
                self.collect_notes(space, &ent.path(), &inner, with_space, out)?;
            } else if name.ends_with(".md") {
                let idx = self
                    .spaces
                    .iter()
                    .position(|s| s.name == space.name)
                    .unwrap_or(0);
                if let Ok(content) = self.read_inner(idx, &inner) {
                    if let Ok(mut text) = String::from_utf8(content) {
                        if let Some(stripped) = text.strip_prefix('\u{feff}') {
                            text = stripped.to_string();
                        }
                        let path = if with_space {
                            format!("{}/{}", space.name, inner)
                        } else {
                            inner
                        };
                        out.push((path, text));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn list_attachments(&self) -> Result<Vec<Node>, AppError> {
        let mut out = Vec::new();
        let multi = self.multihost();
        for (idx, s) in self.spaces.iter().enumerate() {
            let dir = s.root.join("attachments");
            if !dir.exists() {
                continue;
            }
            for ent in std::fs::read_dir(dir)?.filter_map(|e| e.ok()) {
                let name = ent.file_name().to_string_lossy().to_string();
                if ent.file_type()?.is_file() {
                    let inner = format!("attachments/{name}");
                    out.push(Node {
                        name: name.clone(),
                        path: if multi {
                            format!("{}/{}", s.name, inner)
                        } else {
                            inner
                        },
                        kind: "file".into(),
                        children: None,
                    });
                }
            }
            let _ = idx;
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(out)
    }

    pub fn save_attachment(&self, filename: &str, bytes: &[u8]) -> Result<String, AppError> {
        if bytes.len() > 100 * 1024 * 1024 {
            return Err(AppError::BadRequest("attachment exceeds 100 MB".into()));
        }
        let idx = self
            .spaces
            .iter()
            .position(|s| !s.read_only)
            .ok_or_else(|| AppError::BadRequest("no writable space".into()))?;
        let mut safe: String = filename
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || ".-_".contains(c) || (c as u32) > 0x2E80 {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if safe.is_empty() {
            safe = "file".into();
        }
        if safe.len() > 120 {
            safe = safe.chars().take(120).collect();
        }
        let prefix = crate::config::hex(&crypto::random_bytes::<4>());
        let inner = format!("attachments/{prefix}-{safe}");
        let rel = if self.multihost() {
            format!("{}/{}", self.spaces[idx].name, inner)
        } else {
            inner
        };
        self.write_bytes(&rel, bytes)?;
        Ok(rel)
    }

    pub fn mtime(&self, rel: &str) -> Option<u64> {
        let p = self.abs(rel).ok()?;
        let meta = std::fs::metadata(p).ok()?;
        meta.modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_millis() as u64)
    }

    pub fn first_note(&self) -> Option<String> {
        let multi = self.multihost();
        for s in &self.spaces {
            if let Some(n) = self.first_note_in(s, &s.root, "", multi) {
                return Some(n);
            }
        }
        None
    }

    fn first_note_in(
        &self,
        space: &Space,
        dir: &Path,
        prefix: &str,
        with_space: bool,
    ) -> Option<String> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok())
            .collect();
        entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        for ent in entries {
            let name = ent.file_name().to_string_lossy().to_string();
            if name == NONOTE_DIR || name == ".git" || name.starts_with('.') {
                continue;
            }
            let inner = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let meta = std::fs::metadata(ent.path()).ok()?;
            if meta.is_dir() {
                if let Some(n) = self.first_note_in(space, &ent.path(), &inner, with_space) {
                    return Some(n);
                }
            } else if name.ends_with(".md") {
                return Some(if with_space {
                    format!("{}/{}", space.name, inner)
                } else {
                    inner
                });
            }
        }
        None
    }

    /// Encrypt any plaintext note/attachment in a space, in place.
    pub fn encrypt_space(&self, space_name: &str) -> Result<usize, AppError> {
        let idx = self
            .spaces
            .iter()
            .position(|s| s.name == space_name)
            .ok_or_else(|| AppError::BadRequest("unknown space".into()))?;
        if !self.spaces[idx].encrypted {
            return Ok(0);
        }
        let root = self.spaces[idx].root.clone();
        let mut count = 0;
        self.encrypt_dir(&root, "", &mut count)?;
        Ok(count)
    }

    fn encrypt_dir(&self, dir: &Path, prefix: &str, count: &mut usize) -> Result<(), AppError> {
        for ent in std::fs::read_dir(dir)?.filter_map(|e| e.ok()) {
            let name = ent.file_name().to_string_lossy().to_string();
            if name == NONOTE_DIR || name == ".git" || name.starts_with('.') {
                continue;
            }
            let inner = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let meta = std::fs::metadata(ent.path())?;
            if meta.is_dir() {
                self.encrypt_dir(&ent.path(), &inner, count)?;
            } else if name.ends_with(".md") || prefix == "attachments" {
                let blob = std::fs::read(ent.path())?;
                if blob.len() >= MAGIC.len() && &blob[..MAGIC.len()] == MAGIC {
                    continue;
                }
                let enc = crypto::encrypt(&self.key()?, &blob, inner.as_bytes());
                std::fs::write(ent.path(), enc)?;
                *count += 1;
            }
        }
        Ok(())
    }
}

fn open_space(sc: &SpaceConfig, base: &Path) -> Result<Space, AppError> {
    let p = PathBuf::from(&sc.path);
    let root = if p.is_absolute() { p } else { base.join(p) };
    std::fs::create_dir_all(&root)?;
    let root_canon = std::fs::canonicalize(&root)?;
    Ok(Space {
        name: sc.name.clone(),
        root,
        root_canon,
        encrypted: sc.encrypted,
        read_only: sc.read_only,
    })
}

impl Space {
    fn normalize_rel(&self, input: &str) -> Result<String, AppError> {
        let raw = input.trim().trim_start_matches('/');
        if raw.is_empty() {
            return Ok(String::new());
        }
        let mut parts = Vec::new();
        for c in Path::new(raw).components() {
            match c {
                Component::Normal(s) => {
                    let s = s.to_string_lossy().to_string();
                    if s == NONOTE_DIR || s == ".git" {
                        return Err(AppError::BadRequest("reserved path".into()));
                    }
                    parts.push(s);
                }
                Component::CurDir => {}
                _ => return Err(AppError::BadRequest("path traversal is not allowed".into())),
            }
        }
        Ok(parts.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn cfg_one(dir: &Path, encrypted: bool) -> Config {
        Config::create(dir, encrypted, "test-pass-123", "none").unwrap()
    }

    #[test]
    fn rejects_traversal() {
        let dir = TempDir::new().unwrap();
        let cfg = cfg_one(dir.path(), false);
        let v = Vault::new(&cfg, dir.path()).unwrap();
        assert!(v.split("notes/../etc/passwd").is_err());
        assert!(v.split("notes/.nonote/config.toml").is_err());
        assert_eq!(v.split("notes/a/b.md").unwrap().1, "a/b.md");
    }

    #[test]
    fn note_roundtrip_plain() {
        let dir = TempDir::new().unwrap();
        let cfg = cfg_one(dir.path(), false);
        let v = Vault::new(&cfg, dir.path()).unwrap();
        v.write_note("notes/a/b.md", "hello").unwrap();
        assert_eq!(v.read_note("notes/a/b.md").unwrap(), "hello");
        assert_eq!(v.all_notes().unwrap().len(), 1);
    }

    #[test]
    fn note_roundtrip_encrypted() {
        let dir = TempDir::new().unwrap();
        let cfg = cfg_one(dir.path(), true);
        let v = Vault::new(&cfg, dir.path()).unwrap();
        v.unlock("test-pass-123", &cfg).unwrap();
        v.write_note("notes/a/b.md", "secret").unwrap();
        let raw = std::fs::read(v.abs("notes/a/b.md").unwrap()).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"secret"));
        assert_eq!(v.read_note("notes/a/b.md").unwrap(), "secret");
    }

    #[test]
    fn append_block_keeps_one_list() {
        let dir = TempDir::new().unwrap();
        let cfg = cfg_one(dir.path(), true);
        let v = Vault::new(&cfg, dir.path()).unwrap();
        v.unlock("test-pass-123", &cfg).unwrap();
        v.write_note("notes/Journal/day.md", "# day\n").unwrap();
        v.append_block("notes/Journal/day.md", "- 09:00 a").unwrap();
        v.append_block("notes/Journal/day.md", "- 09:01 b\n- 09:01 c").unwrap();
        assert_eq!(
            v.read_note("notes/Journal/day.md").unwrap(),
            "# day\n\n- 09:00 a\n- 09:01 b\n- 09:01 c\n"
        );
        v.append_block("notes/Journal/new.md", "plain").unwrap();
        assert_eq!(v.read_note("notes/Journal/new.md").unwrap(), "plain\n");
        assert!(v.append_block("notes/Journal/day.md", "  ").is_err());
    }

    #[test]
    fn replace_is_exact_and_unique() {
        let dir = TempDir::new().unwrap();
        let cfg = cfg_one(dir.path(), false);
        let v = Vault::new(&cfg, dir.path()).unwrap();
        v.write_note("notes/a.md", "x y x").unwrap();
        assert!(v.replace_in_note("notes/a.md", "x", "z", false).is_err());
        assert!(v.replace_in_note("notes/a.md", "q", "z", false).is_err());
        assert!(v.replace_in_note("notes/a.md", "", "z", false).is_err());
        assert_eq!(v.replace_in_note("notes/a.md", "y", "YY", false).unwrap(), 1);
        assert_eq!(v.read_note("notes/a.md").unwrap(), "x YY x");
        assert_eq!(v.replace_in_note("notes/a.md", "x", "z", true).unwrap(), 2);
        assert_eq!(v.read_note("notes/a.md").unwrap(), "z YY z");
        let (mtime, size) = v.stamp("notes/a.md").unwrap();
        assert!(size == 6 && mtime > 0, "size={size} mtime={mtime}");
    }

    #[test]
    fn trash_lists_and_restores() {
        let dir = TempDir::new().unwrap();
        let cfg = cfg_one(dir.path(), true);
        let v = Vault::new(&cfg, dir.path()).unwrap();
        v.unlock("test-pass-123", &cfg).unwrap();
        v.write_note("notes/gone.md", "secret").unwrap();
        v.delete("notes/gone.md").unwrap();
        assert!(v.read_note("notes/gone.md").is_err());

        let trash = v.list_trash().unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0]["original"].as_str(), Some("notes/gone.md"));
        let entry = trash[0]["name"].as_str().unwrap().to_string();
        assert_eq!(v.restore_trash(&entry).unwrap(), "notes/gone.md");
        assert_eq!(v.read_note("notes/gone.md").unwrap(), "secret");
        assert!(v.list_trash().unwrap().is_empty());

        v.delete("notes/gone.md").unwrap();
        let entry = v.list_trash().unwrap()[0]["name"]
            .as_str()
            .unwrap()
            .to_string();
        v.purge_trash(&entry).unwrap();
        assert!(v.list_trash().unwrap().is_empty());
        assert!(v.purge_trash(&entry).is_err());
    }

    #[test]
    fn move_reencrypts_under_new_path() {
        let dir = TempDir::new().unwrap();
        let cfg = cfg_one(dir.path(), true);
        let v = Vault::new(&cfg, dir.path()).unwrap();
        v.unlock("test-pass-123", &cfg).unwrap();
        v.write_note("notes/a.md", "secret").unwrap();
        v.write_note("notes/dir/b.md", "nested").unwrap();

        v.move_path("notes/a.md", "notes/c.md").unwrap();
        assert_eq!(v.read_note("notes/c.md").unwrap(), "secret");
        assert!(v.read_note("notes/a.md").is_err());

        v.move_path("notes/dir", "notes/moved").unwrap();
        assert_eq!(v.read_note("notes/moved/b.md").unwrap(), "nested");
        assert!(!v.abs("notes/dir").unwrap().exists());
    }

    #[test]
    fn multi_space_paths() {
        let dir = TempDir::new().unwrap();
        let mut cfg = cfg_one(dir.path(), false);
        cfg.spaces.push(SpaceConfig {
            name: "memory".into(),
            path: dir.path().join("mem").to_string_lossy().to_string(),
            encrypted: false,
            read_only: false,
        });
        let v = Vault::new(&cfg, dir.path()).unwrap();
        v.write_note("memory/INDEX.md", "# memory").unwrap();
        let tree = v.tree().unwrap();
        assert_eq!(tree.len(), 2);
        assert_eq!(v.read_note("memory/INDEX.md").unwrap(), "# memory");
    }
}
