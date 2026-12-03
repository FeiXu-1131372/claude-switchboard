//! Minting and caching the short-lived GitLab direct-access token.
//!
//! One PAT exchange returns a one-hour OIDC token plus the `x-gitlab-*`
//! headers the gateway requires. The cache is keyed by provider id, refreshed
//! five minutes before expiry, and serialised per provider so a burst of
//! requests mints once. Failures are cached briefly for the same reason.

use super::secret::Secret;
use anyhow::{anyhow, bail, Context, Result};
use parking_lot::Mutex;
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const REFRESH_MARGIN_SECS: i64 = 300;
const FAILURE_TTL_SECS: i64 = 5;
const MINT_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone)]
pub struct BridgeRoute {
    pub provider_id: String,
    pub gitlab_url: String,
    pub gateway_url: String,
    /// `None` when the row has no PAT yet; minting then fails with the
    /// user-facing "add a token" message instead of a network error.
    pub pat: Option<Secret>,
}

#[derive(Debug)]
pub struct CachedToken {
    pub token: Secret,
    pub headers: BTreeMap<String, String>,
    pub expires_at: i64,
}

#[derive(Default)]
struct Entry {
    token: Option<Arc<CachedToken>>,
    failure: Option<(String, i64)>,
}

#[derive(Default)]
pub struct TokenCache {
    entries: Mutex<HashMap<String, Entry>>,
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Bumped whenever the provider set changes. A mint that started under an
    /// older generation must not repopulate the cache: its PAT or URL may be
    /// the one the user just replaced.
    generation: AtomicU64,
}

#[derive(Deserialize)]
struct MintResponse {
    token: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    expires_at: Option<i64>,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl TokenCache {
    pub async fn token_for(
        &self,
        route: &BridgeRoute,
        http: &reqwest::Client,
    ) -> Result<Arc<CachedToken>> {
        if let Some(token) = self.fresh(&route.provider_id) {
            return Ok(token);
        }

        let lock = self.lock_for(&route.provider_id);
        let _guard = lock.lock().await;

        // Another request may have minted while this one waited.
        if let Some(token) = self.fresh(&route.provider_id) {
            return Ok(token);
        }
        if let Some(message) = self.recent_failure(&route.provider_id) {
            return Err(anyhow!(message));
        }

        let generation = self.generation.load(Ordering::SeqCst);
        match mint(route, http).await {
            Ok(token) => {
                let token = Arc::new(token);
                if self.generation.load(Ordering::SeqCst) == generation {
                    let mut entries = self.entries.lock();
                    entries.insert(
                        route.provider_id.clone(),
                        Entry { token: Some(token.clone()), failure: None },
                    );
                }
                Ok(token)
            }
            Err(error) => {
                let message = format!("{error:#}");
                if self.generation.load(Ordering::SeqCst) == generation {
                    let mut entries = self.entries.lock();
                    entries.insert(
                        route.provider_id.clone(),
                        Entry {
                            token: None,
                            failure: Some((message.clone(), now() + FAILURE_TTL_SECS)),
                        },
                    );
                }
                Err(anyhow!(message))
            }
        }
    }

    /// Drop the cached token for a provider after a 401. `failed` is the token
    /// that received the 401: if another request already refreshed the entry,
    /// leave the newer token alone.
    pub fn invalidate(&self, provider_id: &str, failed: &Arc<CachedToken>) {
        let mut entries = self.entries.lock();
        let Some(entry) = entries.get(provider_id) else {
            return;
        };
        let Some(cached) = entry.token.as_ref() else {
            return;
        };
        if Arc::ptr_eq(cached, failed) {
            entries.remove(provider_id);
        }
    }

    pub fn clear(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.entries.lock().clear();
    }

    fn fresh(&self, provider_id: &str) -> Option<Arc<CachedToken>> {
        let entries = self.entries.lock();
        let token = entries.get(provider_id)?.token.as_ref()?;
        if now() >= token.expires_at - REFRESH_MARGIN_SECS {
            return None;
        }
        Some(token.clone())
    }

    fn recent_failure(&self, provider_id: &str) -> Option<String> {
        let entries = self.entries.lock();
        let (message, until) = entries.get(provider_id)?.failure.as_ref()?;
        if now() < *until {
            return Some(message.clone());
        }
        None
    }

    fn lock_for(&self, provider_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.locks.lock();
        locks
            .entry(provider_id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }
}

async fn mint(route: &BridgeRoute, http: &reqwest::Client) -> Result<CachedToken> {
    let Some(pat) = route.pat.as_ref() else {
        bail!("Add a GitLab personal access token to use this provider.");
    };
    let url = format!(
        "{}/api/v4/ai/third_party_agents/direct_access",
        route.gitlab_url.trim_end_matches('/')
    );
    let response = http
        .post(url)
        .header("PRIVATE-TOKEN", pat.expose())
        .header("Content-Type", "application/json")
        .header("User-Agent", super::USER_AGENT)
        .json(&serde_json::json!({
            "feature_flags": {
                "duo_agent_platform_agentic_chat": true,
                "duo_agent_platform": true,
            }
        }))
        .timeout(std::time::Duration::from_secs(MINT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| anyhow!("Cannot reach {}: {e}", route.gitlab_url))?;

    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        bail!("GitLab rejected the token: check the `ai_features` scope and the Duo Enterprise seat");
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        bail!("This GitLab instance has no AI Gateway / Duo Agent Platform");
    }
    if !status.is_success() {
        bail!("GitLab token mint failed ({status})");
    }

    let body: MintResponse = response
        .json()
        .await
        .context("parse GitLab direct-access response")?;
    let mut headers = body.headers;
    headers.retain(|name, _| !name.eq_ignore_ascii_case("x-api-key"));
    Ok(CachedToken {
        token: Secret::new(body.token),
        headers,
        expires_at: body.expires_at.unwrap_or_else(|| now() + 3000),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(url: String) -> BridgeRoute {
        BridgeRoute {
            provider_id: "p1".into(),
            gitlab_url: url,
            gateway_url: "http://127.0.0.1:1".into(),
            pat: Some(Secret::new("glpat-test")),
        }
    }

    #[tokio::test]
    async fn a_successful_mint_is_cached_and_expires_are_respected() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("POST", "/api/v4/ai/third_party_agents/direct_access")
            .match_header("PRIVATE-TOKEN", "glpat-test")
            .with_status(201)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"token":"oidc-1","headers":{"x-gitlab-realm":"saas","x-api-key":"drop"},"expires_at":9999999999}"#,
            )
            .create_async()
            .await;

        let cache = TokenCache::default();
        let http = reqwest::Client::new();
        let first = cache.token_for(&route(server.url()), &http).await.unwrap();
        assert_eq!(first.token.expose(), "oidc-1");
        assert!(!first.headers.contains_key("x-api-key"));

        let second = cache.token_for(&route(server.url()), &http).await.unwrap();
        assert_eq!(second.token.expose(), "oidc-1");
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn a_rejected_pat_reports_the_scope_and_seat() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("POST", "/api/v4/ai/third_party_agents/direct_access")
            .with_status(403)
            .create_async()
            .await;

        let cache = TokenCache::default();
        let error = cache
            .token_for(&route(server.url()), &reqwest::Client::new())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("ai_features"));
    }

    #[tokio::test]
    async fn clearing_the_cache_forces_the_next_request_to_mint_again() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("POST", "/api/v4/ai/third_party_agents/direct_access")
            .with_status(201)
            .with_header("content-type", "application/json")
            .with_body(r#"{"token":"oidc","expires_at":9999999999}"#)
            .expect(2)
            .create_async()
            .await;
        let cache = TokenCache::default();
        let http = reqwest::Client::new();
        cache.token_for(&route(server.url()), &http).await.unwrap();
        cache.clear();
        cache.token_for(&route(server.url()), &http).await.unwrap();
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn invalidating_a_stale_token_leaves_a_newer_one_cached() {
        let mut server = mockito::Server::new_async().await;
        let mock = server
            .mock("POST", "/api/v4/ai/third_party_agents/direct_access")
            .with_status(201)
            .with_header("content-type", "application/json")
            .with_body(r#"{"token":"oidc","expires_at":9999999999}"#)
            .expect(1)
            .create_async()
            .await;
        let cache = TokenCache::default();
        let http = reqwest::Client::new();
        let cached = cache.token_for(&route(server.url()), &http).await.unwrap();
        let other = Arc::new(CachedToken {
            token: Secret::new("other"),
            headers: BTreeMap::new(),
            expires_at: 9999999999,
        });
        cache.invalidate("p1", &other);
        let again = cache.token_for(&route(server.url()), &http).await.unwrap();
        assert!(Arc::ptr_eq(&cached, &again));
        mock.assert_async().await;
    }

    #[tokio::test]
    async fn minting_without_a_pat_is_a_user_error_not_a_network_call() {
        let mut route = route("http://127.0.0.1:1".into());
        route.pat = None;
        let error = TokenCache::default()
            .token_for(&route, &reqwest::Client::new())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("personal access token"));
    }
}
