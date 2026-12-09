mod api;
mod auth;
mod config;
mod crypto;
mod error;
mod mcp;
mod render;
mod search;
mod state;
mod vault;

use crate::config::Config;
use crate::error::AppError;
use crate::search::SearchIndex;
use crate::state::AppState;
use crate::vault::Vault;
use clap::{Parser, Subcommand};
use notify::Watcher;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(
    name = "nonote",
    version,
    about = "Fast, file-first, encrypted notes with MCP"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a new vault.
    Init {
        root: PathBuf,
        #[arg(long)]
        encrypt: bool,
        #[arg(long)]
        passphrase: Option<String>,
        #[arg(long, default_value = "pass")]
        auth: String,
    },
    /// Run the server.
    Serve {
        root: PathBuf,
        #[arg(long, env = "NONOTE_PORT", default_value_t = 3032)]
        port: u16,
        #[arg(long, env = "NONOTE_HOST", default_value = "127.0.0.1")]
        host: String,
        #[arg(long, env = "NONOTE_PASSPHRASE")]
        passphrase: Option<String>,
    },
    /// Hash a passphrase for config.toml.
    Hash { passphrase: String },
    /// Print the MCP token for this vault.
    Token { root: PathBuf },
    /// Add a space (folder) to an existing vault.
    SpaceAdd {
        root: PathBuf,
        name: String,
        path: String,
        #[arg(long)]
        encrypt: bool,
        #[arg(long)]
        read_only: bool,
        #[arg(long, env = "NONOTE_PASSPHRASE")]
        passphrase: Option<String>,
    },
    /// List the spaces in a vault.
    SpaceList { root: PathBuf },
}

fn main() {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Init {
            root,
            encrypt,
            passphrase,
            auth,
        } => cmd_init(root, encrypt, passphrase, auth),
        Command::Serve {
            root,
            port,
            host,
            passphrase,
        } => cmd_serve(root, host, port, passphrase),
        Command::Hash { passphrase } => crypto::hash_pass(&passphrase)
            .map(|h| println!("{h}"))
            .map_err(|e| e.to_string()),
        Command::Token { root } => Config::load(&root)
            .map(|cfg| {
                let path = root.join(config::NONOTE_DIR).join("mcp-token.txt");
                let _ = std::fs::write(&path, &cfg.mcp_token);
                println!("{}", path.display());
            })
            .map_err(|e| e.to_string()),
        Command::SpaceAdd {
            root,
            name,
            path,
            encrypt,
            read_only,
            passphrase,
        } => cmd_space_add(root, name, path, encrypt, read_only, passphrase),
        Command::SpaceList { root } => cmd_space_list(root),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn cmd_init(
    root: PathBuf,
    encrypt: bool,
    passphrase: Option<String>,
    auth: String,
) -> Result<(), String> {
    if Config::path(&root).exists() {
        return Err(format!(
            "{} already contains a nonote vault",
            root.display()
        ));
    }
    if auth != "pass" && auth != "none" {
        return Err("--auth must be pass or none".into());
    }
    let pass = match passphrase {
        Some(p) => p,
        None => {
            let p = rpassword::prompt_password("Vault passphrase: ").map_err(|e| e.to_string())?;
            let again =
                rpassword::prompt_password("Repeat passphrase: ").map_err(|e| e.to_string())?;
            if p != again {
                return Err("passphrases do not match".into());
            }
            p
        }
    };
    if pass.len() < 8 {
        return Err("passphrase must be at least 8 characters".into());
    }
    let cfg = Config::create(&root, encrypt, &pass, &auth).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(root.join("inbox")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(root.join("attachments")).map_err(|e| e.to_string())?;
    let index = root.join("index.md");
    if !index.exists() {
        let body = "# nonote\n\nFast, file-first notes.\n\n- Ctrl-K: search\n- New note: top-right + or /new\n";
        std::fs::write(index, body).map_err(|e| e.to_string())?;
    }
    let token_path = root.join(config::NONOTE_DIR).join("mcp-token.txt");
    std::fs::write(&token_path, &cfg.mcp_token).map_err(|e| e.to_string())?;
    if encrypt {
        let vault = Vault::new(&cfg, &root).map_err(|e| e.to_string())?;
        vault.unlock(&pass, &cfg).map_err(|e| e.to_string())?;
        let n = vault.encrypt_space("notes").map_err(|e| e.to_string())?;
        if n > 0 {
            println!("encrypted {n} existing files");
        }
    }
    println!("vault: {}", root.display());
    println!("encrypted: {encrypt}");
    println!("auth: {auth}");
    println!("mcp token: {}", token_path.display());
    Ok(())
}

fn cmd_space_add(
    root: PathBuf,
    name: String,
    path: String,
    encrypt: bool,
    read_only: bool,
    passphrase: Option<String>,
) -> Result<(), String> {
    let mut cfg = Config::load(&root).map_err(|e| e.to_string())?;
    cfg.add_space(&name, &path, encrypt, read_only)
        .map_err(|e| e.to_string())?;
    cfg.save(&root).map_err(|e| e.to_string())?;
    if encrypt {
        let pass = passphrase.ok_or("passphrase required to encrypt a space")?;
        let vault = Vault::new(&cfg, &root).map_err(|e| e.to_string())?;
        vault.unlock(&pass, &cfg).map_err(|e| e.to_string())?;
        let n = vault.encrypt_space(&name).map_err(|e| e.to_string())?;
        println!("encrypted {n} existing files in {name}");
    }
    println!("space added: {name} -> {path}");
    Ok(())
}

fn cmd_space_list(root: PathBuf) -> Result<(), String> {
    let cfg = Config::load(&root).map_err(|e| e.to_string())?;
    for s in &cfg.spaces {
        println!(
            "{}\t{}\tencrypted={}\tread_only={}",
            s.name, s.path, s.encrypted, s.read_only
        );
    }
    Ok(())
}

fn cmd_serve(
    root: PathBuf,
    host: String,
    port: u16,
    passphrase: Option<String>,
) -> Result<(), String> {
    let cfg = Config::load(&root).map_err(|e| e.to_string())?;
    let vault = Arc::new(Vault::new(&cfg, &root).map_err(|e| e.to_string())?);
    if cfg.encrypted {
        if let Some(pass) = &passphrase {
            vault.unlock(pass, &cfg).map_err(|e| e.to_string())?;
        }
    }
    let search = Arc::new(RwLock::new(SearchIndex::default()));
    if !vault.is_locked() {
        search
            .write()
            .unwrap()
            .rebuild(&vault)
            .map_err(|e| e.to_string())?;
    }
    let state = Arc::new(AppState {
        vault: vault.clone(),
        cfg: Arc::new(cfg),
        search: search.clone(),
        sessions: Arc::new(RwLock::new(HashMap::new())),
        started: Instant::now(),
        rev: Arc::new(std::sync::atomic::AtomicU64::new(1)),
    });

    // Re-index when files change on disk (agents, git, external editors).
    let dirty = Arc::new(AtomicBool::new(false));
    let dirty_watch = dirty.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    })
    .map_err(|e| e.to_string())?;
    watcher
        .watch(&root, notify::RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        for _ in rx {
            dirty_watch.store(true, Ordering::Relaxed);
        }
    });
    // Keep the watcher alive for the process lifetime.
    Box::leak(Box::new(watcher));

    let addr = format!("{host}:{port}");
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    rt.block_on(async move {
        let search_loop = search.clone();
        let vault_loop = vault.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            loop {
                tick.tick().await;
                if dirty.swap(false, Ordering::Relaxed) && !vault_loop.is_locked() {
                    let _ = search_loop.write().unwrap().rebuild(&vault_loop);
                }
            }
        });

        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|e| format!("bind {addr}: {e}"))?;
        println!("nonote listening on http://{addr}");
        if vault.is_locked() {
            println!("vault is locked; open the web UI and enter the passphrase");
        }
        axum::serve(listener, api::router(state))
            .await
            .map_err(|e| e.to_string())
    })
}

#[allow(dead_code)]
fn _unused(_: AppError) {}
