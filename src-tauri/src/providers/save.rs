use crate::providers::model::{
    generate_client_key, BridgeJson, Provider, ProviderKind, DEFAULT_GITLAB_URL,
    OFFICIAL_PROVIDER_ID,
};
use crate::providers::models;

/// Backend-owned parts of a provider save. The form may propose anything;
/// this decides what is actually persisted, so the invariants do not rest on
/// the WebView.
pub fn prepare_for_save(
    mut incoming: Provider,
    existing: Option<&Provider>,
) -> Result<Provider, String> {
    if incoming.id == OFFICIAL_PROVIDER_ID {
        incoming.kind = ProviderKind::Official;
        incoming.base_url = None;
        incoming.auth_token = None;
        incoming.bridge_json = BridgeJson::default();
        return Ok(incoming);
    }

    if incoming.bridge_json.kind.is_none() {
        incoming.bridge_json = BridgeJson::default();
        // Converting away from a bridge must not keep the routing key as the
        // new endpoint's API key, even if a caller echoes it back.
        let was_bridge = existing.map(|p| p.is_bridge()).unwrap_or(false);
        let old_key = existing.and_then(|p| p.auth_token.clone());
        if was_bridge && incoming.auth_token.is_some() && incoming.auth_token == old_key {
            incoming.auth_token = None;
        }
        return Ok(incoming);
    }

    if let Some(gateway) = incoming.bridge_json.gateway_url.as_deref() {
        if !gateway.trim().is_empty() {
            return Err(
                "gateway_url is a test-only field and cannot be set from the app.".to_string(),
            );
        }
    }

    incoming.kind = ProviderKind::ThirdParty;
    incoming.base_url = None;
    incoming.bridge_json.gateway_url = None;
    incoming.bridge_json.gitlab_url = Some(validate_gitlab_url(
        incoming.bridge_json.gitlab_url.as_deref(),
    )?);

    if let Some(models) = incoming.bridge_json.models.as_deref() {
        if let Some(unknown) = models.iter().find(|id| models::find(id).is_none()) {
            return Err(format!("Unknown GitLab model: {unknown}"));
        }
    }
    let visible = models::normalize_visible(incoming.bridge_json.models.as_deref());
    let default = incoming
        .bridge_json
        .default_model
        .clone()
        .filter(|id| visible.iter().any(|known| known == id))
        .unwrap_or_else(|| models::recommended_default(&visible));
    models::apply_model_env(&mut incoming.env, &visible, &default);
    incoming.bridge_json.models = Some(visible);
    incoming.bridge_json.default_model = Some(default);

    // A key is never taken from the caller. Keep the one this row already
    // had; converting an ordinary provider must not reuse its API token.
    let existing_key = existing
        .filter(|p| p.is_bridge())
        .and_then(|p| p.auth_token.as_deref())
        .filter(|key| !key.is_empty())
        .map(str::to_string);
    incoming.auth_token = Some(existing_key.unwrap_or_else(generate_client_key));

    Ok(incoming)
}

fn validate_gitlab_url(raw: Option<&str>) -> Result<String, String> {
    let trimmed = raw
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or(DEFAULT_GITLAB_URL);
    let normalized = trimmed.trim_end_matches('/');
    let host = normalized.strip_prefix("https://").unwrap_or("");
    if host.is_empty() || host.starts_with('/') || host.chars().any(char::is_whitespace) {
        return Err("GitLab URL must be an https:// URL.".to_string());
    }
    Ok(normalized.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::model::BridgeKind;
    use std::collections::BTreeMap;

    fn plain(id: &str) -> Provider {
        Provider {
            id: id.into(),
            name: "GLM".into(),
            kind: ProviderKind::ThirdParty,
            base_url: Some("https://api.z.ai/api/anthropic".into()),
            auth_token: Some("glm-secret".into()),
            env: BTreeMap::new(),
            extra_args: Vec::new(),
            preset_id: Some("glm".into()),
            sort_index: 1,
            bridge_json: BridgeJson::default(),
            has_pat: false,
        }
    }

    fn bridge(id: &str) -> Provider {
        let mut p = plain(id);
        p.bridge_json = BridgeJson {
            kind: Some(BridgeKind::GitlabDuo),
            gitlab_url: None,
            gateway_url: None,
            models: None,
            default_model: None,
        };
        p
    }

    #[test]
    fn converting_a_plain_provider_to_a_bridge_ignores_its_credentials() {
        let existing = plain("p1");
        let incoming = bridge("p1");
        let saved = prepare_for_save(incoming, Some(&existing)).unwrap();
        assert_eq!(saved.base_url, None);
        let key = saved.auth_token.expect("generated key");
        assert!(key.starts_with("sb-gl-"));
        assert_ne!(key, "glm-secret");
        assert_eq!(
            saved.bridge_json.gitlab_url.as_deref(),
            Some(DEFAULT_GITLAB_URL)
        );
    }

    #[test]
    fn editing_a_bridge_provider_keeps_its_client_key() {
        let existing = bridge("p1");
        let mut existing = existing;
        existing.auth_token = Some("sb-gl-deadbeef".into());
        let incoming = bridge("p1");
        let saved = prepare_for_save(incoming, Some(&existing)).unwrap();
        assert_eq!(saved.auth_token.as_deref(), Some("sb-gl-deadbeef"));
    }

    #[test]
    fn a_client_supplied_key_is_never_kept() {
        let mut incoming = bridge("p1");
        incoming.auth_token = Some("chosen-by-the-client".into());
        let saved = prepare_for_save(incoming, None).unwrap();
        assert_ne!(saved.auth_token.as_deref(), Some("chosen-by-the-client"));
    }

    #[test]
    fn gitlab_url_must_be_https_and_is_normalized() {
        assert!(validate_gitlab_url(Some("http://gitlab.com")).is_err());
        assert!(validate_gitlab_url(Some("https://")).is_err());
        assert!(validate_gitlab_url(Some("https:///path")).is_err());
        assert_eq!(
            validate_gitlab_url(Some("https://gitlab.com/")).unwrap(),
            "https://gitlab.com"
        );
        assert_eq!(validate_gitlab_url(None).unwrap(), DEFAULT_GITLAB_URL);
    }

    #[test]
    fn a_gateway_override_cannot_be_saved_from_the_app() {
        let mut incoming = bridge("p1");
        incoming.bridge_json.gateway_url = Some("http://127.0.0.1:9".into());
        assert!(prepare_for_save(incoming, None).is_err());
    }

    #[test]
    fn converting_a_bridge_back_drops_a_copied_routing_key() {
        let mut existing = bridge("p1");
        existing.auth_token = Some("sb-gl-deadbeef".into());
        let mut incoming = plain("p1");
        incoming.auth_token = Some("sb-gl-deadbeef".into());
        let saved = prepare_for_save(incoming, Some(&existing)).unwrap();
        assert_eq!(saved.auth_token, None);
    }

    #[test]
    fn converting_a_bridge_back_to_a_plain_provider_clears_bridge_json() {
        let existing = bridge("p1");
        let incoming = plain("p1");
        let saved = prepare_for_save(incoming, Some(&existing)).unwrap();
        assert!(saved.bridge_json.kind.is_none());
        assert!(saved.bridge_json.gitlab_url.is_none());
    }

    #[test]
    fn a_bridge_save_keeps_only_the_enabled_models_and_derives_the_env() {
        let mut incoming = bridge("p1");
        incoming.env = BTreeMap::from([
            ("CLAUDE_CODE_MAX_CONTEXT_TOKENS".into(), "200000".into()),
            ("ANTHROPIC_MODEL".into(), "stale-value".into()),
        ]);
        incoming.bridge_json.models = Some(vec![
            "claude-opus-4-8".into(),
            "claude-sonnet-5-5".into(),
            "claude-opus-5".into(),
        ]);
        incoming.bridge_json.default_model = Some("claude-opus-4-8".into());

        let saved = prepare_for_save(incoming, None).unwrap();
        assert_eq!(
            saved.bridge_json.models,
            Some(vec![
                "claude-opus-5".to_string(),
                "claude-opus-4-8".to_string(),
                "claude-sonnet-5-5".to_string(),
            ])
        );
        assert_eq!(
            saved.bridge_json.default_model.as_deref(),
            Some("claude-opus-4-8")
        );
        assert_eq!(
            saved.env.get("ANTHROPIC_MODEL").map(String::as_str),
            Some("gitlab-opus-4-8")
        );
        assert_eq!(
            saved.env.get("ANTHROPIC_DEFAULT_SONNET_MODEL").map(String::as_str),
            Some("gitlab-sonnet-5-5")
        );
        assert_eq!(
            saved.env.get("CLAUDE_CODE_MAX_CONTEXT_TOKENS").map(String::as_str),
            Some("200000")
        );
    }

    #[test]
    fn a_default_that_is_not_enabled_falls_back_to_the_recommended_one() {
        let mut incoming = bridge("p1");
        incoming.bridge_json.models = Some(vec![
            "claude-sonnet-5-5".into(),
            "claude-haiku-4-5-20251001".into(),
        ]);
        incoming.bridge_json.default_model = Some("claude-opus-5".into());
        let saved = prepare_for_save(incoming, None).unwrap();
        assert_eq!(
            saved.bridge_json.default_model.as_deref(),
            Some("claude-sonnet-5-5")
        );
    }

    #[test]
    fn an_unknown_model_cannot_be_saved() {
        let mut incoming = bridge("p1");
        incoming.bridge_json.models = Some(vec!["claude-opus-4-5".into()]);
        assert!(prepare_for_save(incoming, None).is_err());
    }

    #[test]
    fn the_official_row_can_never_become_a_bridge() {
        let mut incoming = bridge(OFFICIAL_PROVIDER_ID);
        incoming.name = "Anthropic (official)".into();
        let saved = prepare_for_save(incoming, None).unwrap();
        assert_eq!(saved.kind, ProviderKind::Official);
        assert!(!saved.is_bridge());
        assert_eq!(saved.auth_token, None);
    }
}
