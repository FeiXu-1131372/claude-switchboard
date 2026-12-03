use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The model family a catalogue entry belongs to. Used to derive the
/// `/model opus|sonnet|haiku|fable` aliases from the enabled set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelFamily {
    Opus,
    Sonnet,
    Haiku,
    Fable,
}

pub struct CatalogueEntry {
    /// What GitLab's Anthropic gateway accepts. No aliases and no bare
    /// `claude-*-4-5` — the dated Haiku/Opus 4.5 ids are the real ones.
    pub id: &'static str,
    pub name: &'static str,
    pub family: ModelFamily,
    /// Ticked in the form and offered as the default without configuration.
    pub default_visible: bool,
}

/// Serializable mirror of a catalogue entry for the form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub family: ModelFamily,
    pub default_visible: bool,
}

/// Prefix that keeps a GitLab model from colliding with an official Claude
/// id in transcripts and in `resolveProvider`.
pub const NAMESPACE: &str = "gitlab-";

/// Newest first within each family; families appear in the same order as
/// Claude Code's alias list.
pub static CATALOGUE: &[CatalogueEntry] = &[
    CatalogueEntry {
        id: "claude-opus-5",
        name: "Claude Opus 5",
        family: ModelFamily::Opus,
        default_visible: true,
    },
    CatalogueEntry {
        id: "claude-opus-4-8",
        name: "Claude Opus 4.8",
        family: ModelFamily::Opus,
        default_visible: false,
    },
    CatalogueEntry {
        id: "claude-opus-4-7",
        name: "Claude Opus 4.7",
        family: ModelFamily::Opus,
        default_visible: false,
    },
    CatalogueEntry {
        id: "claude-opus-4-6",
        name: "Claude Opus 4.6",
        family: ModelFamily::Opus,
        default_visible: false,
    },
    CatalogueEntry {
        id: "claude-opus-4-5-20251101",
        name: "Claude Opus 4.5",
        family: ModelFamily::Opus,
        default_visible: false,
    },
    CatalogueEntry {
        id: "claude-sonnet-5-5",
        name: "Claude Sonnet 5.5",
        family: ModelFamily::Sonnet,
        default_visible: true,
    },
    CatalogueEntry {
        id: "claude-sonnet-5",
        name: "Claude Sonnet 5",
        family: ModelFamily::Sonnet,
        default_visible: false,
    },
    CatalogueEntry {
        id: "claude-sonnet-4-6",
        name: "Claude Sonnet 4.6",
        family: ModelFamily::Sonnet,
        default_visible: false,
    },
    CatalogueEntry {
        id: "claude-haiku-4-5-20251001",
        name: "Claude Haiku 4.5",
        family: ModelFamily::Haiku,
        default_visible: true,
    },
    CatalogueEntry {
        id: "claude-fable-5-2",
        name: "Claude Fable 5.2",
        family: ModelFamily::Fable,
        default_visible: true,
    },
    CatalogueEntry {
        id: "claude-fable-5-1",
        name: "Claude Fable 5.1",
        family: ModelFamily::Fable,
        default_visible: false,
    },
    CatalogueEntry {
        id: "claude-fable-5",
        name: "Claude Fable 5",
        family: ModelFamily::Fable,
        default_visible: false,
    },
];

const MODEL_ENV_KEYS: &[&str] = &[
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
];

pub fn catalogue() -> Vec<ModelInfo> {
    CATALOGUE
        .iter()
        .map(|entry| ModelInfo {
            id: entry.id.to_string(),
            name: entry.name.to_string(),
            family: entry.family,
            default_visible: entry.default_visible,
        })
        .collect()
}

pub fn default_visible() -> Vec<String> {
    CATALOGUE
        .iter()
        .filter(|entry| entry.default_visible)
        .map(|entry| entry.id.to_string())
        .collect()
}

pub fn find(id: &str) -> Option<&'static CatalogueEntry> {
    CATALOGUE.iter().find(|entry| entry.id == id)
}

/// The stored enabled set, cleaned up: only known ids, de-duplicated, in
/// catalogue order. Empty or missing means the built-in default set.
pub fn normalize_visible(models: Option<&[String]>) -> Vec<String> {
    let Some(models) = models else {
        return default_visible();
    };
    let mut out: Vec<String> = CATALOGUE
        .iter()
        .filter(|entry| models.iter().any(|id| id == entry.id))
        .map(|entry| entry.id.to_string())
        .collect();
    if out.is_empty() {
        out = default_visible();
    }
    out
}

/// The model a new row starts on: the newest enabled Sonnet, else the newest
/// enabled entry. Sonnet matches Claude Code's own default and is the safer
/// choice than Opus for background work.
pub fn recommended_default(visible: &[String]) -> String {
    for entry in CATALOGUE {
        if entry.family == ModelFamily::Sonnet && visible.iter().any(|id| id == entry.id) {
            return entry.id.to_string();
        }
    }
    visible
        .first()
        .cloned()
        .unwrap_or_else(|| CATALOGUE[0].id.to_string())
}

/// `/model <alias>` resolution. Each family maps to the newest enabled model
/// of that family; a fully disabled family falls back to its newest known
/// member so Claude Code never receives an id GitLab cannot serve. Fable is
/// optional, so it falls back to the opus alias.
pub fn alias_models(visible: &[String]) -> BTreeMap<&'static str, &'static str> {
    fn newest(family: ModelFamily, visible: &[String]) -> &'static CatalogueEntry {
        CATALOGUE
            .iter()
            .find(|entry| entry.family == family && visible.iter().any(|id| id == entry.id))
            .or_else(|| CATALOGUE.iter().find(|entry| entry.family == family))
            .expect("every family has at least one catalogue entry")
    }

    let opus = newest(ModelFamily::Opus, visible);
    let sonnet = newest(ModelFamily::Sonnet, visible);
    let haiku = newest(ModelFamily::Haiku, visible);
    let fable = CATALOGUE
        .iter()
        .find(|entry| entry.family == ModelFamily::Fable && visible.iter().any(|id| id == entry.id))
        .unwrap_or(opus);

    BTreeMap::from([
        ("ANTHROPIC_DEFAULT_OPUS_MODEL", opus.id),
        ("ANTHROPIC_DEFAULT_SONNET_MODEL", sonnet.id),
        ("ANTHROPIC_DEFAULT_HAIKU_MODEL", haiku.id),
        ("ANTHROPIC_DEFAULT_FABLE_MODEL", fable.id),
        ("ANTHROPIC_SMALL_FAST_MODEL", haiku.id),
    ])
}

/// Resolve a request's model field to a known upstream id. Accepts the
/// namespaced form Claude Code sends and the raw upstream id, so the T0
/// fallback pins keep working.
pub fn to_upstream(requested: &str) -> Option<&'static str> {
    if let Some(entry) = find(requested) {
        return Some(entry.id);
    }
    let rest = requested.strip_prefix(NAMESPACE)?;
    find(&format!("claude-{rest}")).map(|entry| entry.id)
}

pub fn to_namespaced(upstream: &str) -> Option<String> {
    let entry = find(upstream)?;
    let suffix = entry.id.strip_prefix("claude-").unwrap_or(entry.id);
    Some(format!("{NAMESPACE}{suffix}"))
}

pub fn newest_upstream(family: ModelFamily) -> &'static str {
    CATALOGUE
        .iter()
        .find(|entry| entry.family == family)
        .map(|entry| entry.id)
        .unwrap_or(CATALOGUE[0].id)
}

fn family_of(name: &str) -> Option<ModelFamily> {
    let lower = name.to_lowercase();
    if lower.contains("opus") {
        Some(ModelFamily::Opus)
    } else if lower.contains("sonnet") {
        Some(ModelFamily::Sonnet)
    } else if lower.contains("haiku") {
        Some(ModelFamily::Haiku)
    } else if lower.contains("fable") || lower.contains("mythos") {
        Some(ModelFamily::Fable)
    } else {
        None
    }
}

/// Request mapping for the bridge: a known id (namespaced or raw) maps to
/// itself; anything else falls back by family substring, so a Claude Code
/// build that asks for an id GitLab retired still gets a working model.
pub fn resolve_requested(requested: &str) -> (&'static str, bool) {
    if let Some(upstream) = to_upstream(requested) {
        return (upstream, true);
    }
    let family = family_of(requested).unwrap_or(ModelFamily::Sonnet);
    (newest_upstream(family), false)
}

/// Response rewrite: always produce a `gitlab-` id. Known upstream ids map
/// through the catalogue; an unknown id falls back to its family's newest
/// known namespaced id, or to a cleaned-up namespaced form.
pub fn namespaced_for(upstream: &str) -> String {
    if let Some(namespaced) = to_namespaced(upstream) {
        return namespaced;
    }
    if let Some(family) = family_of(upstream) {
        if let Some(namespaced) = to_namespaced(newest_upstream(family)) {
            return namespaced;
        }
    }
    let suffix = upstream
        .strip_prefix("claude-")
        .unwrap_or(upstream)
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
    format!("{NAMESPACE}{suffix}")
}

/// Replace the six Claude Code model variables with values derived from the
/// enabled set and the chosen default. Any other env entry is left alone.
pub fn apply_model_env(
    env: &mut BTreeMap<String, String>,
    visible: &[String],
    default_model: &str,
) {
    for key in MODEL_ENV_KEYS {
        env.remove(*key);
    }
    let default = to_namespaced(default_model).unwrap_or_else(|| default_model.to_string());
    env.insert("ANTHROPIC_MODEL".to_string(), default);
    for (key, upstream) in alias_models(visible) {
        if let Some(namespaced) = to_namespaced(upstream) {
            env.insert(key.to_string(), namespaced);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_ids_are_unique_and_families_are_ordered_newest_first() {
        let mut ids: Vec<&str> = CATALOGUE.iter().map(|entry| entry.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "duplicate catalogue id");

        let opus: Vec<&str> = CATALOGUE
            .iter()
            .filter(|entry| entry.family == ModelFamily::Opus)
            .map(|entry| entry.id)
            .collect();
        assert_eq!(opus.first(), Some(&"claude-opus-5"));
        assert_eq!(opus.last(), Some(&"claude-opus-4-5-20251101"));
    }

    #[test]
    fn the_default_set_is_one_model_per_family() {
        let visible = default_visible();
        assert_eq!(
            visible,
            vec![
                "claude-opus-5",
                "claude-sonnet-5-5",
                "claude-haiku-4-5-20251001",
                "claude-fable-5-2",
            ]
        );
        assert_eq!(recommended_default(&visible), "claude-sonnet-5-5");
    }

    #[test]
    fn unknown_ids_are_dropped_and_empty_falls_back_to_the_default_set() {
        let visible = normalize_visible(Some(&[
            "claude-opus-4-6".to_string(),
            "not-a-model".to_string(),
            "claude-opus-4-6".to_string(),
        ]));
        assert_eq!(visible, vec!["claude-opus-4-6"]);

        assert_eq!(normalize_visible(Some(&[])), default_visible());
        assert_eq!(normalize_visible(None), default_visible());
    }

    #[test]
    fn aliases_follow_the_enabled_set_and_never_fall_off_the_catalogue() {
        let only_48 = normalize_visible(Some(&[
            "claude-opus-4-8".to_string(),
            "claude-sonnet-4-6".to_string(),
        ]));
        let aliases = alias_models(&only_48);
        assert_eq!(aliases["ANTHROPIC_DEFAULT_OPUS_MODEL"], "claude-opus-4-8");
        assert_eq!(aliases["ANTHROPIC_DEFAULT_SONNET_MODEL"], "claude-sonnet-4-6");
        // No haiku enabled: newest known haiku keeps background calls valid.
        assert_eq!(
            aliases["ANTHROPIC_DEFAULT_HAIKU_MODEL"],
            "claude-haiku-4-5-20251001"
        );
        // No fable enabled: falls back to the opus alias.
        assert_eq!(aliases["ANTHROPIC_DEFAULT_FABLE_MODEL"], "claude-opus-4-8");
        assert_eq!(aliases["ANTHROPIC_SMALL_FAST_MODEL"], "claude-haiku-4-5-20251001");
    }

    #[test]
    fn model_env_is_namespaced_and_other_keys_survive() {
        let mut env = BTreeMap::from([
            ("ANTHROPIC_MODEL".to_string(), "stale".to_string()),
            ("CLAUDE_CODE_MAX_CONTEXT_TOKENS".to_string(), "200000".to_string()),
        ]);
        apply_model_env(&mut env, &default_visible(), "claude-opus-4-8");
        assert_eq!(
            env.get("ANTHROPIC_MODEL").map(String::as_str),
            Some("gitlab-opus-4-8")
        );
        assert_eq!(
            env.get("ANTHROPIC_DEFAULT_SONNET_MODEL").map(String::as_str),
            Some("gitlab-sonnet-5-5")
        );
        assert_eq!(
            env.get("CLAUDE_CODE_MAX_CONTEXT_TOKENS").map(String::as_str),
            Some("200000")
        );
    }

    #[test]
    fn unknown_requested_ids_fall_back_by_family() {
        assert_eq!(resolve_requested("claude-sonnet-4-5"), ("claude-sonnet-5-5", false));
        assert_eq!(resolve_requested("gitlab-opus-9"), ("claude-opus-5", false));
        assert_eq!(
            resolve_requested("some-haiku-name"),
            ("claude-haiku-4-5-20251001", false)
        );
        assert_eq!(resolve_requested("mystery-model"), ("claude-sonnet-5-5", false));
    }

    #[test]
    fn every_response_model_becomes_namespaced() {
        assert_eq!(namespaced_for("claude-opus-5"), "gitlab-opus-5");
        assert_eq!(
            namespaced_for("claude-sonnet-9-9"),
            "gitlab-sonnet-5-5"
        );
        assert_eq!(namespaced_for("weird-model"), "gitlab-weird-model");
        assert!(namespaced_for("claude-opus-4-6").starts_with("gitlab-"));
    }

    #[test]
    fn namespaced_and_raw_ids_both_resolve_to_the_upstream_id() {
        assert_eq!(to_upstream("gitlab-opus-5"), Some("claude-opus-5"));
        assert_eq!(to_upstream("claude-opus-5"), Some("claude-opus-5"));
        assert_eq!(
            to_upstream("gitlab-haiku-4-5-20251001"),
            Some("claude-haiku-4-5-20251001")
        );
        assert_eq!(to_upstream("gitlab-opus-4-5"), None);
        assert_eq!(to_upstream("gpt-5.2"), None);
        assert_eq!(
            to_namespaced("claude-sonnet-5-5").as_deref(),
            Some("gitlab-sonnet-5-5")
        );
    }
}
