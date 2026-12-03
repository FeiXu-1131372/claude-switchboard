use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// Anthropic via the accounts subsystem. Applies no env overrides.
    Official,
    ThirdParty,
}

/// Providers whose traffic has to pass through a bridge process inside
/// Switchboard instead of reaching their endpoint directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum BridgeKind {
    GitlabDuo,
}

/// Settings a bridge-backed provider needs. Persisted as one JSON column so a
/// future bridge kind does not need another migration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct BridgeJson {
    /// `None` means this is an ordinary provider, not a bridge provider.
    pub kind: Option<BridgeKind>,
    /// GitLab instance used to mint the short-lived gateway token.
    pub gitlab_url: Option<String>,
    /// Test-only override for the gateway endpoint. Rejected on IPC saves.
    pub gateway_url: Option<String>,
    /// Upstream model ids the user wants offered in the form. `None` means
    /// the built-in default set. Hiding a model only filters the UI; the
    /// bridge still accepts the whole catalogue.
    pub models: Option<Vec<String>>,
    /// Upstream id used for `ANTHROPIC_MODEL`. `None` means the recommended
    /// default for the enabled set.
    pub default_model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: Option<String>,
    pub auth_token: Option<String>,
    pub env: BTreeMap<String, String>,
    /// Appended to the `claude` invocation. Needed because the generated
    /// script execs the binary directly and so bypasses shell functions —
    /// e.g. a `claude()` wrapper that injects --dangerously-skip-permissions.
    pub extra_args: Vec<String>,
    pub preset_id: Option<String>,
    pub sort_index: i64,
    pub bridge_json: BridgeJson,
    /// Computed when the row is read. Never stored on the provider row and
    /// never accepted from the caller.
    pub has_pat: bool,
}

pub const OFFICIAL_PROVIDER_ID: &str = "official";

/// GitLab.com is the default instance; self-managed GitLab is set per row.
pub const DEFAULT_GITLAB_URL: &str = "https://gitlab.com";

/// Length of the random client key, in bytes, before hex encoding.
const CLIENT_KEY_BYTES: usize = 16;

impl Provider {
    pub fn is_bridge(&self) -> bool {
        self.bridge_json.kind.is_some()
    }

    /// The complete env this provider implies. `base_url` and `auth_token`
    /// are stored as dedicated columns for UI convenience but are ordinary
    /// env keys downstream; explicit `env` entries win over both.
    ///
    /// `Official` deliberately returns an empty map: the session must
    /// inherit whatever the accounts subsystem has active.
    ///
    /// A bridge row returns only its explicit env. Its `auth_token` is a
    /// routing key, and its endpoint is the live loopback bridge; neither is
    /// emitted here because the launcher injects them per session.
    pub fn resolved_env(&self) -> BTreeMap<String, String> {
        if self.kind == ProviderKind::Official {
            return BTreeMap::new();
        }
        let mut out = BTreeMap::new();
        if !self.is_bridge() {
            if let Some(url) = self.base_url.as_deref().filter(|s| !s.is_empty()) {
                out.insert("ANTHROPIC_BASE_URL".to_string(), url.to_string());
            }
            if let Some(tok) = self.auth_token.as_deref().filter(|s| !s.is_empty()) {
                out.insert("ANTHROPIC_AUTH_TOKEN".to_string(), tok.to_string());
            }
        }
        for (k, v) in &self.env {
            out.insert(k.clone(), v.clone());
        }
        out
    }
}

/// A per-provider random key Claude Code sends as its bearer token. It only
/// selects a bridge route; it is not a secrecy boundary. Generated on the
/// backend so a caller can never choose it.
pub fn generate_client_key() -> String {
    use std::fmt::Write;

    let bytes: [u8; CLIENT_KEY_BYTES] = rand::random();
    let mut key = String::with_capacity("sb-gl-".len() + CLIENT_KEY_BYTES * 2);
    key.push_str("sb-gl-");
    for byte in bytes {
        // Writing to a String cannot fail.
        let _ = write!(key, "{byte:02x}");
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    fn third_party() -> Provider {
        Provider {
            id: "p1".into(),
            name: "GLM".into(),
            kind: ProviderKind::ThirdParty,
            base_url: Some("https://api.z.ai/api/anthropic".into()),
            auth_token: Some("tok".into()),
            env: BTreeMap::from([("ANTHROPIC_MODEL".to_string(), "glm-5.2".to_string())]),
            extra_args: vec!["--dangerously-skip-permissions".to_string()],
            preset_id: Some("glm".into()),
            sort_index: 1,
            bridge_json: BridgeJson::default(),
            has_pat: false,
        }
    }

    fn bridge() -> Provider {
        Provider {
            id: "p2".into(),
            name: "GitLab Duo".into(),
            kind: ProviderKind::ThirdParty,
            base_url: None,
            auth_token: Some("sb-gl-abc".into()),
            env: BTreeMap::from([
                ("ANTHROPIC_MODEL".to_string(), "gitlab-sonnet-4-6".to_string()),
                ("ANTHROPIC_SMALL_FAST_MODEL".to_string(), "gitlab-haiku-4-5".to_string()),
            ]),
            extra_args: Vec::new(),
            preset_id: Some("gitlab_duo".into()),
            sort_index: 2,
            bridge_json: BridgeJson {
                kind: Some(BridgeKind::GitlabDuo),
                gitlab_url: Some("https://gitlab.com".into()),
                gateway_url: None,
                models: None,
                default_model: None,
            },
            has_pat: true,
        }
    }

    #[test]
    fn resolved_env_merges_columns_and_env() {
        let env = third_party().resolved_env();
        assert_eq!(
            env.get("ANTHROPIC_BASE_URL").map(String::as_str),
            Some("https://api.z.ai/api/anthropic")
        );
        assert_eq!(env.get("ANTHROPIC_AUTH_TOKEN").map(String::as_str), Some("tok"));
        assert_eq!(env.get("ANTHROPIC_MODEL").map(String::as_str), Some("glm-5.2"));
    }

    #[test]
    fn explicit_env_overrides_base_url_column() {
        let mut p = third_party();
        p.env
            .insert("ANTHROPIC_BASE_URL".into(), "https://override.example".into());
        assert_eq!(
            p.resolved_env().get("ANTHROPIC_BASE_URL").map(String::as_str),
            Some("https://override.example")
        );
    }

    #[test]
    fn official_resolves_to_empty_env() {
        let p = Provider {
            id: OFFICIAL_PROVIDER_ID.into(),
            name: "Anthropic (official)".into(),
            kind: ProviderKind::Official,
            base_url: None,
            auth_token: None,
            env: BTreeMap::new(),
            extra_args: Vec::new(),
            preset_id: None,
            sort_index: 0,
            bridge_json: BridgeJson::default(),
            has_pat: false,
        };
        assert!(p.resolved_env().is_empty());
    }

    #[test]
    fn empty_string_credentials_are_not_emitted() {
        let mut p = third_party();
        p.auth_token = Some(String::new());
        assert!(!p.resolved_env().contains_key("ANTHROPIC_AUTH_TOKEN"));
    }

    #[test]
    fn bridge_env_never_carries_the_endpoint_or_the_client_key() {
        let env = bridge().resolved_env();
        assert!(!env.contains_key("ANTHROPIC_BASE_URL"));
        assert!(!env.contains_key("ANTHROPIC_AUTH_TOKEN"));
        assert_eq!(
            env.get("ANTHROPIC_MODEL").map(String::as_str),
            Some("gitlab-sonnet-4-6")
        );
    }

    #[test]
    fn every_default_bridge_json_is_not_a_bridge() {
        assert!(!third_party().is_bridge());
        assert!(bridge().is_bridge());
    }

    #[test]
    fn client_key_has_the_documented_shape_and_is_random() {
        let a = generate_client_key();
        let b = generate_client_key();
        assert_eq!(a.len(), "sb-gl-".len() + CLIENT_KEY_BYTES * 2);
        assert!(a.starts_with("sb-gl-"));
        assert!(a["sb-gl-".len()..].bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
