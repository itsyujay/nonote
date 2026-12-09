use crate::error::AppError;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const NONOTE_DIR: &str = ".nonote";
pub const CONFIG_FILE: &str = "config.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpaceConfig {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    /// "pass" or "none"
    pub auth: String,
    #[serde(default)]
    pub pass_hash: Option<String>,
    pub mcp_token: String,
    /// Global encryption switch; per-space `encrypted` decides which spaces use it.
    #[serde(default)]
    pub encrypted: bool,
    #[serde(default)]
    pub salt: Option<String>,
    #[serde(default)]
    pub check: Option<String>,
    #[serde(default)]
    pub spaces: Vec<SpaceConfig>,
}

impl Config {
    pub fn path(root: &Path) -> PathBuf {
        root.join(NONOTE_DIR).join(CONFIG_FILE)
    }

    pub fn load(root: &Path) -> Result<Self, AppError> {
        let p = Self::path(root);
        let raw = std::fs::read_to_string(&p)
            .map_err(|_| AppError::BadRequest(format!("not a nonote vault: {}", root.display())))?;
        let mut cfg: Config = toml::from_str(&raw)
            .map_err(|e| AppError::BadRequest(format!("invalid config: {e}")))?;
        if cfg.spaces.is_empty() {
            cfg.spaces.push(SpaceConfig {
                name: "notes".into(),
                path: root.to_string_lossy().to_string(),
                encrypted: cfg.encrypted,
                read_only: false,
            });
        }
        Ok(cfg)
    }

    pub fn save(&self, root: &Path) -> Result<(), AppError> {
        let dir = root.join(NONOTE_DIR);
        std::fs::create_dir_all(&dir)?;
        let raw = toml::to_string_pretty(self)
            .map_err(|e| AppError::Internal(format!("serialize config: {e}")))?;
        std::fs::write(Self::path(root), raw)?;
        Ok(())
    }

    pub fn salt_bytes(&self) -> Result<Vec<u8>, AppError> {
        let s = self
            .salt
            .as_ref()
            .ok_or_else(|| AppError::BadRequest("vault is missing its salt".into()))?;
        STANDARD
            .decode(s)
            .map_err(|e| AppError::BadRequest(format!("invalid salt: {e}")))
    }

    pub fn create(
        root: &Path,
        encrypted: bool,
        passphrase: &str,
        auth: &str,
    ) -> Result<Self, AppError> {
        if !root.exists() {
            std::fs::create_dir_all(root)?;
        }
        let salt = if encrypted {
            Some(STANDARD.encode(crate::crypto::random_bytes::<16>()))
        } else {
            None
        };
        let pass_hash = if !encrypted && auth == "pass" {
            Some(crate::crypto::hash_pass(passphrase)?)
        } else {
            None
        };
        let check = if encrypted {
            let salt_raw = STANDARD
                .decode(salt.as_ref().unwrap())
                .map_err(|e| AppError::Internal(e.to_string()))?;
            let key = crate::crypto::derive_key(passphrase, &salt_raw)?;
            let blob = crate::crypto::encrypt(&key, b"nonote-check", b"nonote:check");
            Some(STANDARD.encode(blob))
        } else {
            None
        };
        let cfg = Config {
            version: 2,
            auth: auth.to_string(),
            pass_hash,
            mcp_token: hex(&crate::crypto::random_bytes::<32>()),
            encrypted,
            salt,
            check,
            spaces: vec![SpaceConfig {
                name: "notes".into(),
                path: root.to_string_lossy().to_string(),
                encrypted,
                read_only: false,
            }],
        };
        cfg.save(root)?;
        Ok(cfg)
    }

    pub fn add_space(
        &mut self,
        name: &str,
        path: &str,
        encrypted: bool,
        read_only: bool,
    ) -> Result<(), AppError> {
        if self.spaces.iter().any(|s| s.name == name) {
            return Err(AppError::Conflict(format!("space already exists: {name}")));
        }
        if name.is_empty() || name.contains('/') || name.starts_with('.') {
            return Err(AppError::BadRequest("invalid space name".into()));
        }
        if encrypted && !self.encrypted {
            return Err(AppError::BadRequest(
                "global encryption is off; re-init with --encrypt first".into(),
            ));
        }
        self.spaces.push(SpaceConfig {
            name: name.into(),
            path: path.into(),
            encrypted,
            read_only,
        });
        Ok(())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
