//! In-process bridge between Claude Code and GitLab Duo's Anthropic gateway.
//!
//! Claude Code speaks the Anthropic Messages API but GitLab needs a two-hop
//! token exchange and serves its own model ids. The bridge owns the loopback
//! listener, mints and refreshes the token, maps model ids both ways, and
//! rewrites every response model so transcripts keep a `gitlab-` identity.
//!
//! Shipped code may not unwrap, expect or index; tests may.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing))]

pub mod auth;
pub mod bind;
pub mod forward;
pub mod secret;
pub mod server;

use crate::providers::model::{BridgeKind, DEFAULT_GITLAB_URL};
use crate::store::Db;
use anyhow::{bail, Context, Result};
use auth::{BridgeRoute, TokenCache};
use parking_lot::{Mutex, RwLock};
use rusqlite::params;
use secret::Secret;
use serde::{Deserialize, Serialize};
use server::ServerState;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const GATEWAY_URL: &str = "https://cloud.gitlab.com/ai/v1/proxy/anthropic";
pub const USER_AGENT: &str = "claude-switchboard-gitlab-bridge/1.0";
const LAST_PORT_KEY: &str = "gitlab_bridge_last_port";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct BridgeStatus {
    pub running: bool,
    pub port: Option<u16>,
    pub error: Option<String>,
    pub active_sessions: u32,
}

#[derive(Debug, Clone)]
pub struct BridgeEndpoint {
    pub base_url: String,
    pub port: u16,
}

struct Handle {
    port: u16,
    shutdown: tokio::sync::watch::Sender<bool>,
    routes: Arc<RwLock<HashMap<Arc<str>, Arc<BridgeRoute>>>>,
    tokens: Arc<TokenCache>,
    active: Arc<AtomicUsize>,
}

pub struct GitlabBridge {
    http: reqwest::Client,
    handle: tokio::sync::RwLock<Option<Handle>>,
    /// Serializes start/stop without blocking status or route refreshes for
    /// the 10 s bind-retry window.
    start_lock: tokio::sync::Mutex<()>,
    error: RwLock<Option<String>>,
    running_hint: AtomicBool,
    has_providers: AtomicBool,
    app: Mutex<Option<tauri::AppHandle>>,
}

impl GitlabBridge {
    pub fn new(http: reqwest::Client) -> Self {
        Self {
            http,
            handle: tokio::sync::RwLock::new(None),
            start_lock: tokio::sync::Mutex::new(()),
            error: RwLock::new(None),
            running_hint: AtomicBool::new(false),
            has_providers: AtomicBool::new(false),
            app: Mutex::new(None),
        }
    }

    pub fn set_app(&self, app: tauri::AppHandle) {
        *self.app.lock() = Some(app);
    }

    pub fn has_bridge_rows(db: &Db) -> bool {
        db.list_providers()
            .map(|providers| providers.iter().any(|provider| provider.is_bridge()))
            .unwrap_or(false)
    }

    pub fn set_has_providers(&self, has: bool) {
        self.has_providers.store(has, Ordering::Relaxed);
    }

    pub fn running_hint(&self) -> bool {
        self.running_hint.load(Ordering::Relaxed)
    }

    pub fn has_providers_hint(&self) -> bool {
        self.has_providers.load(Ordering::Relaxed)
    }

    pub fn record_error(&self, error: impl Into<String>) {
        *self.error.write() = Some(error.into());
        self.running_hint.store(false, Ordering::Relaxed);
    }

    pub async fn status(&self) -> BridgeStatus {
        let handle = self.handle.read().await;
        BridgeStatus {
            running: handle.is_some(),
            port: handle.as_ref().map(|handle| handle.port),
            error: self.error.read().clone(),
            active_sessions: handle
                .as_ref()
                .map(|handle| handle.active.load(Ordering::Relaxed) as u32)
                .unwrap_or(0),
        }
    }

    pub async fn ensure_started(&self, db: Arc<Db>) -> Result<BridgeEndpoint> {
        if let Some(handle) = self.handle.read().await.as_ref() {
            return Ok(BridgeEndpoint {
                base_url: format!("http://127.0.0.1:{}", handle.port),
                port: handle.port,
            });
        }
        match self.start(db).await {
            Ok(port) => Ok(BridgeEndpoint {
                base_url: format!("http://127.0.0.1:{port}"),
                port,
            }),
            Err(error) => {
                self.record_error(format!("{error:#}"));
                Err(error)
            }
        }
    }

    pub async fn start(&self, db: Arc<Db>) -> Result<u16> {
        let _start = self.start_lock.lock().await;
        if let Some(handle) = self.handle.read().await.as_ref() {
            return Ok(handle.port);
        }

        let last_port = read_last_port(&db);
        let (listener, port, reused) =
            tokio::task::spawn_blocking(move || bind::bind_with_fallback(last_port))
                .await
                .context("join bind task")?
                .context("bind the GitLab bridge")?;
        let listener = tokio::net::TcpListener::from_std(listener)
            .context("adopt the bridge listener")?;

        let routes = load_routes(&db)?;
        if routes.is_empty() {
            bail!("no GitLab Duo provider is configured with a client key");
        }
        self.has_providers.store(true, Ordering::Relaxed);

        let routes = Arc::new(RwLock::new(routes));
        let tokens = Arc::new(TokenCache::default());
        let active = Arc::new(AtomicUsize::new(0));
        let state = ServerState {
            routes: routes.clone(),
            tokens: tokens.clone(),
            http: self.http.clone(),
            port,
            active: active.clone(),
        };

        let (shutdown, mut shutdown_rx) = tokio::sync::watch::channel(false);
        let app = server::router(state);
        tauri::async_runtime::spawn(async move {
            let server = axum::serve(listener, app).with_graceful_shutdown(async move {
                let _ = shutdown_rx.changed().await;
            });
            if let Err(err) = server.await {
                tracing::error!("GitLab bridge server stopped: {err}");
            }
        });

        write_last_port(&db, port)?;
        *self.handle.write().await = Some(Handle { port, shutdown, routes, tokens, active });
        *self.error.write() = None;
        self.running_hint.store(true, Ordering::Relaxed);

        tracing::info!(port, reused, "GitLab bridge listening on loopback");
        if !reused && last_port.is_some() {
            self.notify_port_changed();
        }
        Ok(port)
    }

    pub async fn stop(&self) {
        let _start = self.start_lock.lock().await;
        let taken = {
            let mut slot = self.handle.write().await;
            slot.take()
        };
        if let Some(handle) = taken {
            let _ = handle.shutdown.send(true);
            tracing::info!(port = handle.port, "GitLab bridge stopped");
        }
        self.running_hint.store(false, Ordering::Relaxed);
    }

    /// Rebuild the key map after a provider save or delete. A running bridge
    /// picks the change up without a restart; tokens are dropped so a new PAT
    /// or URL is used immediately.
    pub async fn refresh_routes(&self, db: &Db) -> Result<()> {
        let routes = load_routes(db)?;
        self.has_providers.store(!routes.is_empty(), Ordering::Relaxed);
        if routes.is_empty() {
            // The last GitLab Duo provider is gone; do not leave a listener
            // running with no keys.
            let running = self.handle.read().await.is_some();
            if running {
                self.stop().await;
            }
            return Ok(());
        }
        let handle = self.handle.read().await;
        if let Some(handle) = handle.as_ref() {
            *handle.routes.write() = routes;
            handle.tokens.clear();
        }
        Ok(())
    }

    fn notify_port_changed(&self) {
        let Some(app) = self.app.lock().clone() else {
            return;
        };
        use tauri_plugin_notification::NotificationExt;
        let _ = app
            .notification()
            .builder()
            .title("Switchboard's GitLab bridge")
            .body(
                "Switchboard's GitLab bridge could not reuse its previous port. GitLab sessions started earlier must be restarted.",
            )
            .show();
    }
}

fn load_routes(db: &Db) -> Result<HashMap<Arc<str>, Arc<BridgeRoute>>> {
    let mut routes = HashMap::new();
    for provider in db.list_providers()? {
        if provider.bridge_json.kind != Some(BridgeKind::GitlabDuo) {
            continue;
        }
        let Some(key) = provider
            .auth_token
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
        else {
            continue;
        };
        let pat = db.get_provider_pat(&provider.id)?.map(Secret::new);
        let gitlab_url = provider
            .bridge_json
            .gitlab_url
            .clone()
            .unwrap_or_else(|| DEFAULT_GITLAB_URL.to_string());
        let gateway_url = provider
            .bridge_json
            .gateway_url
            .clone()
            .unwrap_or_else(|| GATEWAY_URL.to_string());
        routes.insert(
            Arc::from(key),
            Arc::new(BridgeRoute {
                provider_id: provider.id.clone(),
                gitlab_url,
                gateway_url,
                pat,
            }),
        );
    }
    Ok(routes)
}

fn read_last_port(db: &Db) -> Option<u16> {
    let conn = db.conn();
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        params![LAST_PORT_KEY],
        |row| row.get::<_, String>(0),
    )
    .ok()
    .and_then(|value| value.parse().ok())
}

fn write_last_port(db: &Db, port: u16) -> Result<()> {
    db.conn()
        .execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![LAST_PORT_KEY, port.to_string()],
        )
        .context("persist the GitLab bridge port")?;
    Ok(())
}

/// The dedicated client: no total timeout (a long generation is not a
/// failure), a 30 s connect timeout, and a read timeout that only measures
/// silence between chunks.
pub fn build_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(300))
        .user_agent(USER_AGENT)
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .build()
        .context("build the GitLab bridge HTTP client")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_persisted_port_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        assert_eq!(read_last_port(&db), None);
        write_last_port(&db, 47821).unwrap();
        assert_eq!(read_last_port(&db), Some(47821));
    }

    #[test]
    fn a_row_without_a_client_key_is_not_a_route() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        db.seed_official_provider().unwrap();
        assert!(load_routes(&db).unwrap().is_empty());
    }
}
