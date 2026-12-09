use crate::config::NONOTE_DIR;
use crate::crypto::{self, KEY_LEN};
use crate::error::AppError;
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::sync::RwLock;

pub struct Vault {
    pub root: PathBuf,
    root_canon: PathBuf,
    pub encrypted: bool,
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

impl Vault {
    pub fn new(root: PathBuf, encrypted: bool) -> Result<Self, AppError> {
        std::fs::create_dir_all(&root)?;
        let root_canon = std::fs::canonicalize(&root)?;
        std::fs::create_dir_all(root.join(NONOTE_DIR).join("tmp"))?;
        std::fs::create_dir_all(root.join(NONOTE_DIR).join("trash"))?;
        Ok(Self {
            root,
            root_canon,
            encrypted,
            key: RwLock::new(None),
        })
    }

    pub fn is_locked(&self) -> bool {
        self.encrypted && self.key.read().unwrap().is_none()
    }

    pub fn set_key(&self, key: [u8; KEY_LEN]) {
        *self.key.write().unwrap() = Some(key);
    }

    pub fn unlock(&self, passphrase: &str, cfg: &crate::config::Config) -> Result<(), AppError> {
        let salt = cfg.salt_bytes()?;
        let key = crypto::derive_key(passphrase, &salt)?;
        let check = cfg
            .check
            .as_ref()
            .ok_or_else(|| AppError::BadRequest("vault check missing".into()))?;
        let blob = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, check)
            .map_err(|e| AppError::Internal(e.to_string()))?;
        crypto::decrypt(&key, &blob, b"nonote:check")?;
        self.set_key(key);
        Ok(())
    }

    fn key(&self) -> Result<[u8; KEY_LEN], AppError> {
        if !self.encrypted {
            return Ok([0u8; KEY_LEN]);
        }
        self.key
            .read()
            .unwrap()
            .ok_or_else(|| AppError::Locked("vault is locked".into()))
    }

    pub fn normalize_rel(&self, input: &str) -> Result<String, AppError> {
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

    pub fn abs(&self, rel: &str) -> Result<PathBuf, AppError> {
        let rel = self.normalize_rel(rel)?;
        let p = if rel.is_empty() {
            self.root.clone()
        } else {
            self.root
                .join(rel.replace('/', std::path::MAIN_SEPARATOR_STR))
        };
        Ok(p)
    }

    fn abs_existing(&self, rel: &str) -> Result<PathBuf, AppError> {
        let p = self.abs(rel)?;
        let canon = std::fs::canonicalize(&p)?;
        if !canon.starts_with(&self.root_canon) {
            return Err(AppError::BadRequest("path escapes the vault".into()));
        }
        Ok(canon)
    }

    pub fn read_bytes(&self, rel: &str) -> Result<Vec<u8>, AppError> {
        let p = self.abs_existing(rel)?;
        let blob = std::fs::read(p)?;
        if self.encrypted {
            let key = self.key()?;
            crypto::decrypt(&key, &blob, rel.as_bytes())
        } else {
            Ok(blob)
        }
    }

    pub fn write_bytes(&self, rel: &str, data: &[u8]) -> Result<(), AppError> {
        let rel = self.normalize_rel(rel)?;
        if rel.is_empty() {
            return Err(AppError::BadRequest("path is required".into()));
        }
        let dest = self.abs(&rel)?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
            let canon_parent = std::fs::canonicalize(parent)?;
            if !canon_parent.starts_with(&self.root_canon) {
                return Err(AppError::BadRequest("path escapes the vault".into()));
            }
        }
        let payload = if self.encrypted {
            let key = self.key()?;
            crypto::encrypt(&key, data, rel.as_bytes())
        } else {
            data.to_vec()
        };
        let tmp = self.root.join(NONOTE_DIR).join("tmp").join(format!(
            "{}-{}",
            std::process::id(),
            crate::config::hex(&crypto::random_bytes::<8>())
        ));
        std::fs::write(&tmp, payload)?;
        if dest.exists() {
            std::fs::remove_file(&dest)?;
        }
        std::fs::rename(&tmp, &dest)?;
        Ok(())
    }

    pub fn read_note(&self, rel: &str) -> Result<String, AppError> {
        let abs = self.abs(rel)?;
        if abs.extension().and_then(|e| e.to_str()) != Some("md") {
            return Err(AppError::BadRequest("only .md notes are supported".into()));
        }
        String::from_utf8(self.read_bytes(rel)?)
            .map_err(|_| AppError::BadRequest("note is not valid UTF-8".into()))
    }

    pub fn write_note(&self, rel: &str, content: &str) -> Result<(), AppError> {
        let rel = self.normalize_rel(rel)?;
        if !rel.ends_with(".md") {
            return Err(AppError::BadRequest("note path must end with .md".into()));
        }
        self.write_bytes(&rel, content.as_bytes())
    }

    pub fn tree(&self) -> Result<Vec<Node>, AppError> {
        Ok(self.walk_dir(&self.root, "", 0)?)
    }

    fn walk_dir(&self, dir: &Path, prefix: &str, depth: usize) -> Result<Vec<Node>, AppError> {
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
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let ft = ent.file_type()?;
            if ft.is_dir() {
                let children = self.walk_dir(&ent.path(), &path, depth + 1)?;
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
            let ad = a.kind == "dir";
            let bd = b.kind == "dir";
            bd.cmp(&ad)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }

    pub fn mkdir(&self, rel: &str) -> Result<(), AppError> {
        let rel = self.normalize_rel(rel)?;
        if rel.is_empty() {
            return Err(AppError::BadRequest("path is required".into()));
        }
        std::fs::create_dir_all(self.abs(&rel)?)?;
        Ok(())
    }

    pub fn move_path(&self, from: &str, to: &str) -> Result<(), AppError> {
        let from = self.normalize_rel(from)?;
        let to = self.normalize_rel(to)?;
        if from.is_empty() || to.is_empty() {
            return Err(AppError::BadRequest(
                "source and destination are required".into(),
            ));
        }
        let src = self.abs_existing(&from)?;
        let dst = self.abs(&to)?;
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if dst.exists() {
            return Err(AppError::Conflict("destination already exists".into()));
        }
        std::fs::rename(src, dst)?;
        Ok(())
    }

    pub fn delete(&self, rel: &str) -> Result<(), AppError> {
        let rel = self.normalize_rel(rel)?;
        if rel.is_empty() {
            return Err(AppError::BadRequest("path is required".into()));
        }
        let src = self.abs_existing(&rel)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let name = src
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "item".into());
        let trash = self
            .root
            .join(NONOTE_DIR)
            .join("trash")
            .join(format!("{stamp}-{name}"));
        std::fs::rename(src, trash)?;
        Ok(())
    }

    pub fn all_notes(&self) -> Result<Vec<(String, String)>, AppError> {
        let mut out = Vec::new();
        self.collect_notes(&self.root, "", &mut out)?;
        Ok(out)
    }

    fn collect_notes(
        &self,
        dir: &Path,
        prefix: &str,
        out: &mut Vec<(String, String)>,
    ) -> Result<(), AppError> {
        for ent in std::fs::read_dir(dir)?.filter_map(|e| e.ok()) {
            let name = ent.file_name().to_string_lossy().to_string();
            if name == NONOTE_DIR || name == ".git" || name.starts_with('.') {
                continue;
            }
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let ft = ent.file_type()?;
            if ft.is_dir() {
                self.collect_notes(&ent.path(), &path, out)?;
            } else if name.ends_with(".md") {
                if let Ok(content) = self.read_note(&path) {
                    out.push((path, content));
                }
            }
        }
        Ok(())
    }

    pub fn list_attachments(&self) -> Result<Vec<Node>, AppError> {
        let dir = self.root.join("attachments");
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for ent in std::fs::read_dir(dir)?.filter_map(|e| e.ok()) {
            let name = ent.file_name().to_string_lossy().to_string();
            if ent.file_type()?.is_file() {
                out.push(Node {
                    name: name.clone(),
                    path: format!("attachments/{name}"),
                    kind: "file".into(),
                    children: None,
                });
            }
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(out)
    }

    pub fn save_attachment(&self, filename: &str, bytes: &[u8]) -> Result<String, AppError> {
        if bytes.len() > 100 * 1024 * 1024 {
            return Err(AppError::BadRequest("attachment exceeds 100 MB".into()));
        }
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
        let rel = format!("attachments/{prefix}-{safe}");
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
            .map(|d| d.as_secs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn vault(encrypted: bool) -> (TempDir, Vault) {
        let dir = TempDir::new().unwrap();
        let v = Vault::new(dir.path().to_path_buf(), encrypted).unwrap();
        (dir, v)
    }

    #[test]
    fn rejects_traversal() {
        let (_d, v) = vault(false);
        assert!(v.normalize_rel("../etc/passwd").is_err());
        assert_eq!(v.normalize_rel("/abs/path").unwrap(), "abs/path");
        assert!(v.normalize_rel(".nonote/config.toml").is_err());
        assert_eq!(v.normalize_rel("a/b.md").unwrap(), "a/b.md");
    }

    #[test]
    fn note_roundtrip_plain() {
        let (_d, v) = vault(false);
        v.write_note("a/b.md", "hello").unwrap();
        assert_eq!(v.read_note("a/b.md").unwrap(), "hello");
        assert_eq!(v.all_notes().unwrap().len(), 1);
    }

    #[test]
    fn note_roundtrip_encrypted() {
        let (_d, v) = vault(true);
        let key = [9u8; KEY_LEN];
        v.set_key(key);
        v.write_note("a/b.md", "secret").unwrap();
        let raw = std::fs::read(v.abs("a/b.md").unwrap()).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"secret"));
        assert_eq!(v.read_note("a/b.md").unwrap(), "secret");
    }
}
