//! Explicit translation status, manual review workflow, and revision-aware language variants (#33).
//!
//! Every translation is immutably tied to one `source_revision_id`. When a story's published
//! revision advances (for example via a correction), older translations are automatically
//! flagged as stale and are never mixed with the newer revision's prose, citations or
//! disagreements. Manual translation and review require no AI provider.

use crate::{
    auth::{self, Permission, Session},
    content::{ContentBlock, Revision, valid_id, valid_language, validate_blocks},
    error::AppError,
    sourcing::{Disagreement, claim_ids},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgPool, types::Json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationMethod {
    Manual,
    Assisted,
    Legacy,
}
impl TranslationMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Assisted => "assisted",
            Self::Legacy => "legacy",
        }
    }
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Manual => "Traduction manuelle",
            Self::Assisted => "Traduction assistée",
            Self::Legacy => "Traduction d'archive importée",
        }
    }
    fn parse(value: &str) -> Result<Self, AppError> {
        match value {
            "manual" => Ok(Self::Manual),
            "assisted" => Ok(Self::Assisted),
            "legacy" => Ok(Self::Legacy),
            _ => Err(AppError::InvalidData),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationReviewState {
    Draft,
    Reviewed,
    LegacyUnverified,
}
impl TranslationReviewState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Reviewed => "reviewed",
            Self::LegacyUnverified => "legacy_unverified",
        }
    }
    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Draft => "Brouillon non relu",
            Self::Reviewed => "Traduction relue",
            Self::LegacyUnverified => "Traduction d'archive non vérifiée",
        }
    }
    fn parse(value: &str) -> Result<Self, AppError> {
        match value {
            "draft" => Ok(Self::Draft),
            "reviewed" => Ok(Self::Reviewed),
            "legacy_unverified" => Ok(Self::LegacyUnverified),
            _ => Err(AppError::InvalidData),
        }
    }
}

/// Reader-safe disagreement representation supporting both modern attributed disagreements
/// and imported legacy `disagreements_fr` entries without inventing attribution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayPosition {
    pub attribution: Option<String>,
    pub statement: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayDisagreement {
    pub subject: String,
    pub positions: Vec<DisplayPosition>,
}

fn check_id(id: &str) -> Result<(), AppError> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(AppError::Validation("Invalid identifier."))
    }
}

pub fn parse_display_disagreements(value: &Value) -> Vec<DisplayDisagreement> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items.iter().take(50) {
        if let Ok(modern) = serde_json::from_value::<Disagreement>(item.clone()) {
            out.push(DisplayDisagreement {
                subject: modern.subject,
                positions: modern
                    .positions
                    .into_iter()
                    .map(|p| DisplayPosition {
                        attribution: Some(p.attribution),
                        statement: format!("Ancre [{}]", p.claim_id),
                    })
                    .collect(),
            });
            continue;
        }
        // Legacy format: {"point": "...", "positions": ["...", "..."]}
        if let (Some(point), Some(positions)) = (
            item.get("point").and_then(Value::as_str),
            item.get("positions").and_then(Value::as_array),
        ) {
            let parsed: Vec<DisplayPosition> = positions
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(|s| DisplayPosition {
                    attribution: None,
                    statement: s.to_owned(),
                })
                .collect();
            if !point.trim().is_empty() && !parsed.is_empty() {
                out.push(DisplayDisagreement {
                    subject: point.to_owned(),
                    positions: parsed,
                });
            }
        }
    }
    out
}

/// Public translation record loaded strictly from `news.public_translations`.
#[derive(Clone, Debug)]
pub struct PublicTranslation {
    pub id: String,
    pub source_revision_id: String,
    pub language: String,
    pub number: i32,
    pub title: String,
    pub standfirst: Option<String>,
    pub summary: Option<String>,
    pub body: Vec<ContentBlock>,
    pub disagreements: Vec<DisplayDisagreement>,
    pub method: TranslationMethod,
    pub review_state: TranslationReviewState,
    pub created_at: DateTime<Utc>,
}

impl PublicTranslation {
    pub fn is_partial(&self) -> bool {
        self.title.trim().is_empty() || !self.body.iter().any(ContentBlock::has_prose)
    }
}

#[derive(sqlx::FromRow)]
pub(crate) struct RawPublicTranslation {
    pub id: String,
    pub source_revision_id: String,
    pub language: String,
    pub number: i32,
    pub title: String,
    pub body: Json<Vec<ContentBlock>>,
    pub disagreements: Json<Value>,
    pub method: String,
    pub review_state: String,
    pub created_at: DateTime<Utc>,
    pub standfirst: Option<String>,
    pub summary: Option<String>,
}

impl TryFrom<RawPublicTranslation> for PublicTranslation {
    type Error = AppError;
    fn try_from(raw: RawPublicTranslation) -> Result<Self, AppError> {
        if !valid_id(&raw.id)
            || !valid_id(&raw.source_revision_id)
            || !valid_language(&raw.language)
            || raw.number <= 0
            || !validate_blocks(&raw.body.0)
        {
            return Err(AppError::InvalidData);
        }
        Ok(Self {
            id: raw.id,
            source_revision_id: raw.source_revision_id,
            language: raw.language.to_ascii_lowercase(),
            number: raw.number,
            title: raw.title,
            standfirst: raw.standfirst,
            summary: raw.summary,
            body: raw.body.0,
            disagreements: parse_display_disagreements(&raw.disagreements.0),
            method: TranslationMethod::parse(&raw.method)?,
            review_state: TranslationReviewState::parse(&raw.review_state)?,
            created_at: raw.created_at,
        })
    }
}

/// Private admin view of a translation record (includes actor, draft state, provenance).
#[derive(Clone, Debug)]
pub struct AdminTranslation {
    pub id: String,
    pub source_revision_id: String,
    pub source_revision_number: i32,
    pub language: String,
    pub number: i32,
    pub title: String,
    pub standfirst: Option<String>,
    pub summary: Option<String>,
    pub body: Vec<ContentBlock>,
    pub disagreements: Vec<DisplayDisagreement>,
    pub method: TranslationMethod,
    pub review_state: TranslationReviewState,
    pub actor_id: String,
    pub provenance: Value,
    pub is_current_revision: bool,
    pub is_stale: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VariantAvailability {
    Original,
    Current {
        method: TranslationMethod,
        review_state: TranslationReviewState,
        partial: bool,
    },
    Stale {
        stale_revision_id: String,
        method: TranslationMethod,
        review_state: TranslationReviewState,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageOption {
    pub language: String,
    pub label: String,
    pub href: String,
    pub active: bool,
    pub availability: VariantAvailability,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolutionNotice {
    None,
    ShowingTranslation {
        language: String,
        method: TranslationMethod,
        review_state: TranslationReviewState,
        partial: bool,
    },
    UntranslatedFallback {
        requested: String,
        showing: String,
    },
    StaleTranslationFallback {
        requested: String,
        showing: String,
        stale_revision_id: String,
    },
    UnsupportedLocaleFallback {
        requested: String,
        showing: String,
    },
}

/// Deterministic, single-revision resolved story presentation for public reading.
/// Guarantees headline, standfirst, summary, body, citations and disagreements never mix
/// across different revisions.
#[derive(Clone, Debug)]
pub struct ResolvedVariant {
    pub story_id: String,
    pub revision_id: String,
    pub original_language: String,
    pub active_language: String,
    pub title: String,
    pub standfirst: Option<String>,
    pub summary: Option<String>,
    pub body: Vec<ContentBlock>,
    pub translated_disagreements: Option<Vec<DisplayDisagreement>>,
    pub notice: ResolutionNotice,
    pub options: Vec<LanguageOption>,
}

pub fn language_label_fr(code: &str) -> String {
    match code.to_ascii_lowercase().as_str() {
        "fr" => "Français".into(),
        "en" => "Anglais".into(),
        "nl" => "Néerlandais".into(),
        "de" => "Allemand".into(),
        "es" => "Espagnol".into(),
        "it" => "Italien".into(),
        "pt" => "Portugais".into(),
        "ar" => "Arabe".into(),
        "uk" => "Ukrainien".into(),
        "pl" => "Polonais".into(),
        "ru" => "Russe".into(),
        "zh" => "Chinois".into(),
        "ja" => "Japonais".into(),
        "und" => "Langue non déterminée".into(),
        other => other.to_uppercase(),
    }
}

pub fn variant_href(story_id: &str, revision_param: Option<&str>, lang: &str) -> String {
    let encoded_id = urlencoding_segment(story_id);
    match revision_param {
        Some(rev) => format!(
            "/story/{encoded_id}?revision={}&lang={lang}",
            urlencoding_segment(rev)
        ),
        None => format!("/story/{encoded_id}?lang={lang}"),
    }
}

fn urlencoding_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

/// Pure deterministic resolver given the active revision, its current-revision translations,
/// and any stale translations belonging to older revisions of the same story.
pub fn resolve_variant(
    story_id: &str,
    active_revision: &Revision,
    revision_param: Option<&str>,
    current_translations: &[PublicTranslation],
    older_translations: &[PublicTranslation],
    requested_lang: Option<&str>,
    default_language: &str,
) -> ResolvedVariant {
    let orig_lang = active_revision.language.to_ascii_lowercase();
    let default_lang = default_language.to_ascii_lowercase();

    // Pick highest-numbered translation per language for the active revision.
    let mut current_by_lang: BTreeMap<String, &PublicTranslation> = BTreeMap::new();
    for tr in current_translations {
        if tr.source_revision_id != active_revision.id {
            continue;
        }
        let key = tr.language.to_ascii_lowercase();
        if key == orig_lang {
            continue;
        }
        current_by_lang
            .entry(key)
            .and_modify(|existing| {
                if tr.number > existing.number {
                    *existing = tr;
                }
            })
            .or_insert(tr);
    }

    // Track stale languages that existed on older revisions of this story but NOT on this revision.
    let mut stale_by_lang: BTreeMap<String, &PublicTranslation> = BTreeMap::new();
    for tr in older_translations {
        if tr.source_revision_id == active_revision.id {
            continue;
        }
        let key = tr.language.to_ascii_lowercase();
        if key == orig_lang || current_by_lang.contains_key(&key) {
            continue;
        }
        stale_by_lang
            .entry(key)
            .and_modify(|existing| {
                if tr.created_at > existing.created_at
                    || (tr.created_at == existing.created_at && tr.number > existing.number)
                {
                    *existing = tr;
                }
            })
            .or_insert(tr);
    }

    // Determine effective language and notice.
    let (chosen_translation, notice) = match requested_lang.map(str::trim).filter(|s| !s.is_empty())
    {
        Some(raw) if raw.eq_ignore_ascii_case("original") => (None, ResolutionNotice::None),
        Some(raw) if !valid_language(raw) => (
            None,
            ResolutionNotice::UnsupportedLocaleFallback {
                requested: raw.chars().take(35).collect(),
                showing: orig_lang.clone(),
            },
        ),
        Some(raw) => {
            let req = raw.to_ascii_lowercase();
            if req == orig_lang {
                (None, ResolutionNotice::None)
            } else if let Some(tr) = current_by_lang.get(&req).copied() {
                (
                    Some(tr),
                    ResolutionNotice::ShowingTranslation {
                        language: tr.language.clone(),
                        method: tr.method,
                        review_state: tr.review_state,
                        partial: tr.is_partial(),
                    },
                )
            } else if let Some(stale) = stale_by_lang.get(&req).copied() {
                // Never mix stale translation prose with the current revision's citations/claims.
                (
                    None,
                    ResolutionNotice::StaleTranslationFallback {
                        requested: req,
                        showing: orig_lang.clone(),
                        stale_revision_id: stale.source_revision_id.clone(),
                    },
                )
            } else {
                (
                    None,
                    ResolutionNotice::UntranslatedFallback {
                        requested: req,
                        showing: orig_lang.clone(),
                    },
                )
            }
        }
        None => {
            if orig_lang == default_lang {
                (None, ResolutionNotice::None)
            } else if let Some(tr) = current_by_lang
                .get(&default_lang)
                .copied()
                .filter(|tr| tr.review_state == TranslationReviewState::Reviewed)
            {
                (
                    Some(tr),
                    ResolutionNotice::ShowingTranslation {
                        language: tr.language.clone(),
                        method: tr.method,
                        review_state: tr.review_state,
                        partial: tr.is_partial(),
                    },
                )
            } else if let Some(stale) = stale_by_lang.get(&default_lang).copied() {
                (
                    None,
                    ResolutionNotice::StaleTranslationFallback {
                        requested: default_lang.clone(),
                        showing: orig_lang.clone(),
                        stale_revision_id: stale.source_revision_id.clone(),
                    },
                )
            } else {
                (
                    None,
                    ResolutionNotice::UntranslatedFallback {
                        requested: default_lang.clone(),
                        showing: orig_lang.clone(),
                    },
                )
            }
        }
    };

    let active_language = chosen_translation
        .map(|tr| tr.language.clone())
        .unwrap_or_else(|| orig_lang.clone());

    // Build consistent content bundle from ONE revision.
    // For partial legacy translations (e.g. translated title with empty body), retain original body
    // explicitly while keeping the partial notice visible so readers never see an empty article.
    let (title, standfirst, summary, body, translated_disagreements) = match chosen_translation {
        Some(tr) => {
            let title = if tr.title.trim().is_empty() {
                active_revision.title.clone()
            } else {
                tr.title.clone()
            };
            let body = if tr.body.iter().any(ContentBlock::has_prose) {
                tr.body.clone()
            } else {
                active_revision.body.clone()
            };
            let standfirst = tr
                .standfirst
                .clone()
                .or_else(|| active_revision.standfirst.clone());
            let summary = tr
                .summary
                .clone()
                .or_else(|| active_revision.summary.clone());
            let disagreements = if tr.disagreements.is_empty() {
                None
            } else {
                Some(tr.disagreements.clone())
            };
            (title, standfirst, summary, body, disagreements)
        }
        None => (
            active_revision.title.clone(),
            active_revision.standfirst.clone(),
            active_revision.summary.clone(),
            active_revision.body.clone(),
            None,
        ),
    };

    // Build deterministic language switcher options (original first, then current, then stale).
    let mut options = Vec::new();
    options.push(LanguageOption {
        language: orig_lang.clone(),
        label: language_label_fr(&orig_lang),
        href: variant_href(story_id, revision_param, &orig_lang),
        active: active_language == orig_lang,
        availability: VariantAvailability::Original,
    });
    for (lang, tr) in &current_by_lang {
        options.push(LanguageOption {
            language: lang.clone(),
            label: language_label_fr(lang),
            href: variant_href(story_id, revision_param, lang),
            active: active_language == *lang,
            availability: VariantAvailability::Current {
                method: tr.method,
                review_state: tr.review_state,
                partial: tr.is_partial(),
            },
        });
    }
    for (lang, stale) in &stale_by_lang {
        options.push(LanguageOption {
            language: lang.clone(),
            label: language_label_fr(lang),
            href: variant_href(story_id, Some(&stale.source_revision_id), lang),
            active: false,
            availability: VariantAvailability::Stale {
                stale_revision_id: stale.source_revision_id.clone(),
                method: stale.method,
                review_state: stale.review_state,
            },
        });
    }

    ResolvedVariant {
        story_id: story_id.to_owned(),
        revision_id: active_revision.id.clone(),
        original_language: orig_lang,
        active_language,
        title,
        standfirst,
        summary,
        body,
        translated_disagreements,
        notice,
        options,
    }
}

#[derive(Clone, Debug)]
pub struct TranslationDraftInput {
    pub source_revision_id: String,
    pub language: String,
    pub title: String,
    pub standfirst: Option<String>,
    pub summary: Option<String>,
    pub body: Vec<ContentBlock>,
    pub disagreements: Vec<Disagreement>,
    pub method: TranslationMethod,
    pub note: String,
}

#[derive(Clone)]
pub struct TranslationService {
    pool: PgPool,
}

impl TranslationService {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Create an immutable draft translation linked to one exact source revision (no AI required).
    pub async fn create_draft(
        &self,
        session: &Session,
        input: TranslationDraftInput,
    ) -> Result<AdminTranslation, AppError> {
        check_id(&input.source_revision_id)?;
        let lang = input.language.trim().to_ascii_lowercase();
        if !valid_language(&lang) {
            return Err(AppError::Validation("Invalid translation language tag."));
        }
        if matches!(input.method, TranslationMethod::Legacy) {
            return Err(AppError::Validation(
                "Manual or assisted translation cannot use legacy method.",
            ));
        }
        if input.title.trim().is_empty()
            || input.title.chars().count() > 500
            || input.title.contains('\0')
            || input.note.trim().is_empty()
            || input.note.chars().count() > 2000
            || input.note.contains('\0')
        {
            return Err(AppError::Validation(
                "Translation requires a valid title and revision note.",
            ));
        }
        if input
            .standfirst
            .as_deref()
            .is_some_and(|s| s.chars().count() > 2000 || s.contains('\0'))
            || input
                .summary
                .as_deref()
                .is_some_and(|s| s.chars().count() > 2000 || s.contains('\0'))
        {
            return Err(AppError::Validation("Invalid translation overview fields."));
        }
        if !validate_blocks(&input.body) || !input.body.iter().any(ContentBlock::has_prose) {
            return Err(AppError::Validation(
                "Translation body must contain valid structured prose.",
            ));
        }
        validate_disagreements(&input.disagreements)?;

        let (mut tx, actor) = auth::begin_authorised(&self.pool, session, Permission::Edit).await?;

        #[derive(sqlx::FromRow)]
        struct SourceRev {
            number: i32,
            language: String,
            body: Json<Vec<ContentBlock>>,
            story_state: String,
            current_revision_id: Option<String>,
            published_revision_id: Option<String>,
        }
        let rev: SourceRev = sqlx::query_as(
            "SELECT r.number, r.language, r.body, s.state AS story_state, \
                    s.current_revision_id, s.published_revision_id \
             FROM news.story_revisions r \
             JOIN news.stories s ON s.id = r.story_id \
             WHERE r.id = $1 FOR SHARE OF s",
        )
        .bind(&input.source_revision_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| AppError::database("translation_source_rev", e))?
        .ok_or(AppError::NotFound)?;

        if rev.story_state == "withdrawn" {
            return Err(AppError::Conflict);
        }
        if rev.language.eq_ignore_ascii_case(&lang) {
            return Err(AppError::Validation(
                "Translation language must differ from the source revision language.",
            ));
        }

        // Enforce claim consistency: translated claim anchors must exist in the exact source revision.
        let source_claims: BTreeSet<&str> = claim_ids(&rev.body.0);
        let translated_claims: BTreeSet<&str> = claim_ids(&input.body);
        if !translated_claims.is_subset(&source_claims) {
            return Err(AppError::Validation(
                "Translated claim anchors must match claim IDs in the linked source revision.",
            ));
        }

        let next_number: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(number), 0) + 1 FROM news.translations \
             WHERE source_revision_id = $1 AND language = $2",
        )
        .bind(&input.source_revision_id)
        .bind(&lang)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::database("translation_next_num", e))?;

        let provenance = serde_json::json!({
            "method": input.method.as_str(),
            "source_revision_id": input.source_revision_id,
            "source_revision_number": rev.number,
            "source_language": rev.language,
            "note": input.note.trim(),
            "ai_used": matches!(input.method, TranslationMethod::Assisted),
        });

        let disagreements_json =
            serde_json::to_value(&input.disagreements).map_err(|_| AppError::InvalidData)?;

        #[derive(sqlx::FromRow)]
        struct Inserted {
            id: String,
            created_at: DateTime<Utc>,
        }
        let inserted: Inserted = sqlx::query_as(
            "INSERT INTO news.translations(\
                source_revision_id, language, number, title, standfirst, summary, body, \
                disagreements, method, review_state, actor_id, provenance\
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,'draft',$10,$11) \
             RETURNING id, created_at",
        )
        .bind(&input.source_revision_id)
        .bind(&lang)
        .bind(next_number)
        .bind(input.title.trim())
        .bind(
            input
                .standfirst
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        )
        .bind(
            input
                .summary
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        )
        .bind(Json(&input.body))
        .bind(Json(&disagreements_json))
        .bind(input.method.as_str())
        .bind(actor.id())
        .bind(Json(&provenance))
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::database("translation_insert", e))?;

        let is_current = rev.current_revision_id.as_deref()
            == Some(input.source_revision_id.as_str())
            || rev.published_revision_id.as_deref() == Some(input.source_revision_id.as_str());
        let is_stale = rev
            .published_revision_id
            .as_deref()
            .is_some_and(|p| p != input.source_revision_id);

        tx.commit()
            .await
            .map_err(|e| AppError::database("translation_commit", e))?;

        Ok(AdminTranslation {
            id: inserted.id,
            source_revision_id: input.source_revision_id,
            source_revision_number: rev.number,
            language: lang,
            number: next_number,
            title: input.title.trim().to_owned(),
            standfirst: input
                .standfirst
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            summary: input
                .summary
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            body: input.body,
            disagreements: parse_display_disagreements(&disagreements_json),
            method: input.method,
            review_state: TranslationReviewState::Draft,
            actor_id: actor.id().to_owned(),
            provenance,
            is_current_revision: is_current,
            is_stale,
            created_at: inserted.created_at,
        })
    }

    /// Approve a draft translation by appending an immutable `reviewed` version tied to the exact
    /// same `source_revision_id`. Requires Publisher permission and live session revalidation.
    pub async fn approve_draft(
        &self,
        session: &Session,
        draft_translation_id: &str,
        review_note: &str,
    ) -> Result<AdminTranslation, AppError> {
        check_id(draft_translation_id)?;
        if review_note.trim().is_empty()
            || review_note.chars().count() > 2000
            || review_note.contains('\0')
        {
            return Err(AppError::Validation("Approval requires a review note."));
        }
        let (mut tx, actor) =
            auth::begin_authorised(&self.pool, session, Permission::Publish).await?;

        #[derive(sqlx::FromRow)]
        struct DraftRow {
            id: String,
            source_revision_id: String,
            source_revision_number: i32,
            language: String,
            title: String,
            standfirst: Option<String>,
            summary: Option<String>,
            body: Json<Vec<ContentBlock>>,
            disagreements: Json<Value>,
            method: String,
            review_state: String,
            actor_id: String,
            provenance: Json<Value>,
            story_state: String,
            current_revision_id: Option<String>,
            published_revision_id: Option<String>,
        }
        let draft: DraftRow = sqlx::query_as(
            "SELECT t.id, t.source_revision_id, r.number AS source_revision_number, t.language, \
                    t.title, t.standfirst, t.summary, t.body, t.disagreements, t.method, \
                    t.review_state, t.actor_id, t.provenance, s.state AS story_state, \
                    s.current_revision_id, s.published_revision_id \
             FROM news.translations t \
             JOIN news.story_revisions r ON r.id = t.source_revision_id \
             JOIN news.stories s ON s.id = r.story_id \
             WHERE t.id = $1 FOR UPDATE OF s",
        )
        .bind(draft_translation_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| AppError::database("translation_approve_load", e))?
        .ok_or(AppError::NotFound)?;

        if draft.story_state == "withdrawn" || draft.review_state != "draft" {
            return Err(AppError::Conflict);
        }

        let next_number: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(number), 0) + 1 FROM news.translations \
             WHERE source_revision_id = $1 AND language = $2",
        )
        .bind(&draft.source_revision_id)
        .bind(&draft.language)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::database("translation_approve_num", e))?;

        let provenance = serde_json::json!({
            "approved_from_translation_id": draft.id,
            "draft_actor_id": draft.actor_id,
            "reviewed_by": actor.id(),
            "review_note": review_note.trim(),
            "method": draft.method,
            "source_revision_id": draft.source_revision_id,
            "source_revision_number": draft.source_revision_number,
            "prior_provenance": draft.provenance.0,
        });

        #[derive(sqlx::FromRow)]
        struct Inserted {
            id: String,
            created_at: DateTime<Utc>,
        }
        let inserted: Inserted = sqlx::query_as(
            "INSERT INTO news.translations(\
                source_revision_id, language, number, title, standfirst, summary, body, \
                disagreements, method, review_state, actor_id, provenance\
             ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,'reviewed',$10,$11) \
             RETURNING id, created_at",
        )
        .bind(&draft.source_revision_id)
        .bind(&draft.language)
        .bind(next_number)
        .bind(&draft.title)
        .bind(&draft.standfirst)
        .bind(&draft.summary)
        .bind(Json(&draft.body.0))
        .bind(Json(&draft.disagreements.0))
        .bind(&draft.method)
        .bind(actor.id())
        .bind(Json(&provenance))
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::database("translation_approve_insert", e))?;

        let is_current = draft.current_revision_id.as_deref()
            == Some(draft.source_revision_id.as_str())
            || draft.published_revision_id.as_deref() == Some(draft.source_revision_id.as_str());
        let is_stale = draft
            .published_revision_id
            .as_deref()
            .is_some_and(|p| p != draft.source_revision_id);

        tx.commit()
            .await
            .map_err(|e| AppError::database("translation_approve_commit", e))?;

        Ok(AdminTranslation {
            id: inserted.id,
            source_revision_id: draft.source_revision_id,
            source_revision_number: draft.source_revision_number,
            language: draft.language,
            number: next_number,
            title: draft.title,
            standfirst: draft.standfirst,
            summary: draft.summary,
            body: draft.body.0,
            disagreements: parse_display_disagreements(&draft.disagreements.0),
            method: TranslationMethod::parse(&draft.method)?,
            review_state: TranslationReviewState::Reviewed,
            actor_id: actor.id().to_owned(),
            provenance,
            is_current_revision: is_current,
            is_stale,
            created_at: inserted.created_at,
        })
    }

    /// List all translations across revisions of a story, explicitly flagging stale ones.
    pub async fn list_for_story(
        &self,
        session: &Session,
        story_id: &str,
    ) -> Result<Vec<AdminTranslation>, AppError> {
        check_id(story_id)?;
        let (mut tx, _) = auth::begin_authorised(&self.pool, session, Permission::Edit).await?;

        #[derive(sqlx::FromRow)]
        struct Row {
            id: String,
            source_revision_id: String,
            source_revision_number: i32,
            language: String,
            number: i32,
            title: String,
            standfirst: Option<String>,
            summary: Option<String>,
            body: Json<Vec<ContentBlock>>,
            disagreements: Json<Value>,
            method: String,
            review_state: String,
            actor_id: String,
            provenance: Json<Value>,
            current_revision_id: Option<String>,
            published_revision_id: Option<String>,
            created_at: DateTime<Utc>,
        }
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT t.id, t.source_revision_id, r.number AS source_revision_number, t.language, \
                    t.number, t.title, t.standfirst, t.summary, t.body, t.disagreements, t.method, \
                    t.review_state, t.actor_id, t.provenance, s.current_revision_id, \
                    s.published_revision_id, t.created_at \
             FROM news.translations t \
             JOIN news.story_revisions r ON r.id = t.source_revision_id \
             JOIN news.stories s ON s.id = r.story_id \
             WHERE s.id = $1 \
             ORDER BY r.number DESC, t.language ASC, t.number DESC LIMIT 100",
        )
        .bind(story_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| AppError::database("translation_list", e))?;

        tx.commit()
            .await
            .map_err(|e| AppError::database("translation_list_commit", e))?;

        rows.into_iter()
            .map(|r| {
                let reference_rev = r
                    .published_revision_id
                    .as_deref()
                    .or(r.current_revision_id.as_deref());
                let is_current = r.current_revision_id.as_deref()
                    == Some(r.source_revision_id.as_str())
                    || r.published_revision_id.as_deref() == Some(r.source_revision_id.as_str());
                let is_stale = reference_rev.is_some_and(|ref_id| ref_id != r.source_revision_id);
                Ok(AdminTranslation {
                    id: r.id,
                    source_revision_id: r.source_revision_id,
                    source_revision_number: r.source_revision_number,
                    language: r.language,
                    number: r.number,
                    title: r.title,
                    standfirst: r.standfirst,
                    summary: r.summary,
                    body: r.body.0,
                    disagreements: parse_display_disagreements(&r.disagreements.0),
                    method: TranslationMethod::parse(&r.method)?,
                    review_state: TranslationReviewState::parse(&r.review_state)?,
                    actor_id: r.actor_id,
                    provenance: r.provenance.0,
                    is_current_revision: is_current,
                    is_stale,
                    created_at: r.created_at,
                })
            })
            .collect()
    }
}

fn validate_disagreements(disagreements: &[Disagreement]) -> Result<(), AppError> {
    if disagreements.len() > 20 {
        return Err(AppError::Validation("Too many translated disagreements."));
    }
    for d in disagreements {
        if d.subject.trim().is_empty()
            || d.subject.chars().count() > 1000
            || d.subject.contains('\0')
            || !(2..=20).contains(&d.positions.len())
            || d.positions.iter().any(|p| {
                p.attribution.trim().is_empty()
                    || p.attribution.chars().count() > 300
                    || p.attribution.contains('\0')
                    || !crate::content::valid_claim_id(&p.claim_id)
            })
        {
            return Err(AppError::Validation(
                "Each translated disagreement must have a subject and at least two attributed positions.",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{ArticleFormat, ArticleKind};

    fn sample_revision(id: &str, language: &str, title: &str) -> Revision {
        Revision {
            id: id.into(),
            story_id: "story-1".into(),
            title: title.into(),
            standfirst: Some("Original standfirst".into()),
            summary: Some("Original summary".into()),
            body: vec![ContentBlock::Claim {
                id: "c1".into(),
                text: "Original English claim.".into(),
            }],
            language: language.into(),
            format: ArticleFormat::Brief,
            kind: ArticleKind::Reporting,
            topics: vec!["science".into()],
            geography: vec!["world".into()],
            created_at: Utc::now(),
        }
    }

    fn sample_translation(
        rev_id: &str,
        lang: &str,
        number: i32,
        title: &str,
        body: Vec<ContentBlock>,
    ) -> PublicTranslation {
        PublicTranslation {
            id: format!("tr-{rev_id}-{lang}-{number}"),
            source_revision_id: rev_id.into(),
            language: lang.into(),
            number,
            title: title.into(),
            standfirst: Some("Chapô traduit".into()),
            summary: Some("Résumé traduit".into()),
            body,
            disagreements: Vec::new(),
            method: TranslationMethod::Manual,
            review_state: TranslationReviewState::Reviewed,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn resolves_current_partial_stale_untranslated_and_unsupported_variants() {
        let rev2 = sample_revision("rev-2", "en", "Corrected English title");
        let current_fr = sample_translation(
            "rev-2",
            "fr",
            1,
            "Titre français relu",
            vec![ContentBlock::Claim {
                id: "c1".into(),
                text: "Affirmation traduite.".into(),
            }],
        );
        let stale_de = sample_translation(
            "rev-1",
            "de",
            1,
            "Veralteter Titel",
            vec![ContentBlock::Paragraph {
                text: "Alter Text".into(),
            }],
        );

        // Default French resolves to current FR translation.
        let r = resolve_variant(
            "story-1",
            &rev2,
            None,
            std::slice::from_ref(&current_fr),
            std::slice::from_ref(&stale_de),
            None,
            "fr",
        );
        assert_eq!(r.active_language, "fr");
        assert_eq!(r.title, "Titre français relu");
        assert!(matches!(
            r.notice,
            ResolutionNotice::ShowingTranslation { partial: false, .. }
        ));

        // Requesting stale German falls back to current original English without mixing rev-1 prose.
        let r_stale = resolve_variant(
            "story-1",
            &rev2,
            None,
            std::slice::from_ref(&current_fr),
            std::slice::from_ref(&stale_de),
            Some("de"),
            "fr",
        );
        assert_eq!(r_stale.active_language, "en");
        assert_eq!(r_stale.title, "Corrected English title");
        assert!(matches!(
            r_stale.notice,
            ResolutionNotice::StaleTranslationFallback { ref stale_revision_id, .. } if stale_revision_id == "rev-1"
        ));

        // Requesting unavailable Spanish falls back honestly to original.
        let r_untr = resolve_variant(
            "story-1",
            &rev2,
            None,
            std::slice::from_ref(&current_fr),
            &[],
            Some("es"),
            "fr",
        );
        assert_eq!(r_untr.active_language, "en");
        assert!(matches!(
            r_untr.notice,
            ResolutionNotice::UntranslatedFallback { .. }
        ));

        // Invalid locale tag is rejected gracefully with fallback notice.
        let r_bad = resolve_variant(
            "story-1",
            &rev2,
            None,
            &[current_fr],
            &[],
            Some("../<script>"),
            "fr",
        );
        assert_eq!(r_bad.active_language, "en");
        assert!(matches!(
            r_bad.notice,
            ResolutionNotice::UnsupportedLocaleFallback { .. }
        ));

        // Partial legacy translation (title only, empty body) preserves original prose and marks partial.
        let partial_fr = sample_translation("rev-2", "fr", 1, "Titre partiel", vec![]);
        let r_part = resolve_variant("story-1", &rev2, None, &[partial_fr], &[], Some("fr"), "fr");
        assert_eq!(r_part.title, "Titre partiel");
        assert_eq!(r_part.body, rev2.body);
        assert!(matches!(
            r_part.notice,
            ResolutionNotice::ShowingTranslation { partial: true, .. }
        ));
    }
}
