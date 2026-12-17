//! Editorial settings shared by web and future worker/publishing services.
use crate::content::ArticleFormat;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WordBudget {
    pub min_words: u32,
    pub max_words: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Formats {
    pub brief: WordBudget,
    pub standard: WordBudget,
    pub analysis: WordBudget,
}

/// Edition composition guidance; warnings never rewrite or automatically publish content.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EditionPolicy {
    pub min_stories: u32,
    pub max_stories: u32,
    pub stale_after_hours: u32,
    pub max_section_share_percent: u32,
    pub required_sections: Vec<String>,
}
impl Default for EditionPolicy {
    fn default() -> Self {
        Self {
            min_stories: 3,
            max_stories: 12,
            stale_after_hours: 48,
            max_section_share_percent: 60,
            required_sections: vec![],
        }
    }
}

/// Data-sharing policy controlling what source material may leave the host for optional AI drafting.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DataSharingMode {
    Disabled,
    MetadataOnly,
    LicensedAndOriginalOnly,
}
impl DataSharingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::MetadataOnly => "metadata_only",
            Self::LicensedAndOriginalOnly => "licensed_and_original_only",
        }
    }
}

/// Optional AI drafting configuration. Disabled by default; never permits automatic publication.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AiDraftingConfig {
    pub provider: String,
    #[serde(default)]
    pub model: Option<String>,
    pub data_sharing_mode: DataSharingMode,
    pub max_requests_per_day: u32,
    pub max_cost_cents_per_day: u32,
    pub max_input_bytes: usize,
    pub max_output_bytes: usize,
    pub timeout_seconds: u64,
    #[serde(default)]
    pub credential_env: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EditorialPolicy {
    pub version: u32,
    pub default_language: String,
    pub publication_timezone: String,
    pub publication_mode: String,
    pub audience: String,
    pub formats: Formats,
    #[serde(default)]
    pub language_formats: BTreeMap<String, Formats>,
    pub reading_words_per_minute: u32,
    pub edition_target_minutes: u32,
    #[serde(default)]
    pub edition: EditionPolicy,
    pub length_override_requires_reason: bool,
    pub ai_drafting_enabled: bool,
    #[serde(default)]
    pub ai_drafting: Option<AiDraftingConfig>,
    pub automatic_publication_enabled: bool,
}

impl EditorialPolicy {
    pub fn repository() -> Self {
        Self::parse(include_str!("../../../config/editorial.json"))
            .expect("validated bundled editorial policy")
    }
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > 65536 {
            return Err("Editorial policy exceeds its size limit");
        }
        let policy: Self =
            serde_json::from_str(text).map_err(|_| "Invalid editorial JSON schema")?;
        policy.validate()?;
        Ok(policy)
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        let policy = self;
        if policy.version != 1 {
            return Err("Unsupported editorial policy version");
        }
        if policy.publication_mode != "manual" || policy.automatic_publication_enabled {
            return Err("Only manual publication is supported; automatic publication is forbidden");
        }
        if policy.ai_drafting_enabled {
            let Some(ai) = &policy.ai_drafting else {
                return Err(
                    "AI drafting requires explicit provider, data-sharing and budget configuration",
                );
            };
            if ai.provider.trim().is_empty()
                || ai.provider.len() > 100
                || !ai.provider.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                })
                || ai.provider == "none"
            {
                return Err("Invalid AI drafting provider identifier");
            }
            if ai.model.as_deref().is_some_and(|m| {
                m.trim().is_empty() || m.len() > 120 || m.chars().any(|c| c.is_control())
            }) {
                return Err("Invalid AI drafting model identifier");
            }
            if ai.data_sharing_mode == DataSharingMode::Disabled {
                return Err("AI drafting requires an explicit data-sharing policy");
            }
            if ai.max_requests_per_day == 0
                || ai.max_requests_per_day > 10_000
                || ai.max_cost_cents_per_day == 0
                || ai.max_cost_cents_per_day > 1_000_000
                || !(1..=262_144).contains(&ai.max_input_bytes)
                || !(1..=262_144).contains(&ai.max_output_bytes)
                || !(1..=120).contains(&ai.timeout_seconds)
            {
                return Err("AI drafting limits and timeout must be positive and bounded");
            }
            if let Some(env_name) = &ai.credential_env {
                if env_name.is_empty()
                    || env_name.len() > 80
                    || !env_name
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                {
                    return Err(
                        "AI drafting credential_env must be a valid uppercase environment variable name",
                    );
                }
            } else if ai.provider != "fake" {
                return Err("Non-local AI providers require an explicit credential_env handle");
            }
        } else if let Some(ai) = &policy.ai_drafting
            && ai.data_sharing_mode != DataSharingMode::Disabled
            && ai.provider != "none"
            && (ai.max_requests_per_day == 0 || ai.timeout_seconds == 0)
        {
            return Err("AI drafting limits and timeout must be positive and bounded");
        }
        if policy.default_language != "fr" || policy.audience.trim().is_empty() {
            return Err("The initial reader interface requires French and an audience description");
        }
        if policy
            .publication_timezone
            .parse::<chrono_tz::Tz>()
            .is_err()
        {
            return Err("Invalid publication timezone");
        }
        if policy.reading_words_per_minute == 0 || policy.edition_target_minutes == 0 {
            return Err("Reading and edition budgets must be positive");
        }
        let edition = &policy.edition;
        let mut sections = std::collections::BTreeSet::new();
        if edition.min_stories == 0
            || edition.max_stories < edition.min_stories
            || edition.max_stories > 100
            || edition.stale_after_hours == 0
            || edition.stale_after_hours > 8760
            || !(1..=100).contains(&edition.max_section_share_percent)
            || edition.required_sections.len() > 20
            || edition.required_sections.iter().any(|s| {
                s.is_empty()
                    || s.len() > 40
                    || !s
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                    || !sections.insert(s)
            })
        {
            return Err("Invalid edition composition guidance");
        }
        if policy.language_formats.len() > 20
            || policy
                .language_formats
                .keys()
                .any(|key| !crate::content::valid_language(key) || key.to_ascii_lowercase() != *key)
        {
            return Err("Invalid language word-budget overrides");
        }
        for budget in std::iter::once(&policy.formats)
            .chain(policy.language_formats.values())
            .flat_map(|f| [&f.brief, &f.standard, &f.analysis])
        {
            if budget.min_words == 0 || budget.max_words < budget.min_words {
                return Err("Invalid article word budget");
            }
        }
        Ok(())
    }
    pub fn budget(&self, language: &str, format: ArticleFormat) -> &WordBudget {
        let language = language.to_ascii_lowercase();
        let formats = self
            .language_formats
            .get(&language)
            .or_else(|| {
                self.language_formats
                    .get(language.split('-').next().unwrap_or("und"))
            })
            .unwrap_or(&self.formats);
        match format {
            ArticleFormat::Brief => &formats.brief,
            ArticleFormat::Standard => &formats.standard,
            ArticleFormat::Analysis => &formats.analysis,
        }
    }
    pub fn length_fingerprint(&self) -> String {
        use sha2::{Digest, Sha256};
        let value = serde_json::json!({"count_policy":"word-v1","formats":self.formats,
            "language_formats":self.language_formats,"requires_reason":self.length_override_requires_reason,
            "reading_words_per_minute":self.reading_words_per_minute});
        format!("{:x}", Sha256::digest(value.to_string().as_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const POLICY: &str = include_str!("../../../config/editorial.json");

    #[test]
    fn accepts_the_repository_policy() {
        let policy = EditorialPolicy::parse(POLICY).unwrap();
        assert_eq!(policy.formats.standard.max_words, 600);
    }

    #[test]
    fn rejects_unimplemented_publication_modes_and_unknown_settings() {
        assert!(
            EditorialPolicy::parse(&POLICY.replace(
                "\"ai_drafting_enabled\": false",
                "\"ai_drafting_enabled\": true"
            ))
            .is_err()
        );
        assert!(
            EditorialPolicy::parse(
                &POLICY.replace("\"version\": 1", "\"version\": 1, \"typo\": 1")
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_bad_budgets_and_timezones() {
        assert!(
            EditorialPolicy::parse(&POLICY.replace("\"min_words\": 80", "\"min_words\": 999"))
                .is_err()
        );
        assert!(EditorialPolicy::parse(&POLICY.replace("Europe/Brussels", "not/a-zone")).is_err());
        assert!(
            EditorialPolicy::parse(&POLICY.replace(
                "\"reading_words_per_minute\": 200",
                "\"reading_words_per_minute\": 0"
            ))
            .is_err()
        );
    }
}
