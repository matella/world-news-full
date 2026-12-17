//! Indexed multilingual full-text search and bounded public filters (#38, #24).
//!
//! Queries ONLY restricted public views (`public_stories`, `public_translations`,
//! `public_citations`, `public_edition_entries`, `public_editions`), deduplicates per story,
//! distinguishes original vs translated matches, uses shared `Taxonomy` rules, and constructs
//! plain-text snippets escaped by Askama (never raw HTML `ts_headline`).

use crate::{
    content::{ArticleFormat, ArticleKind, ContentBlock, valid_id},
    error::AppError,
    taxonomy::{Tag, Taxonomy},
};
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{PgPool, types::Json};

pub const MAX_QUERY_CHARS: usize = 200;
pub const PAGE_SIZE: i64 = 20;
pub const MAX_OFFSET: i64 = 1000;

/// Supported Postgres full-text search dictionaries with explicit `simple` fallback.
pub fn regconfig_name(lang: Option<&str>) -> &'static str {
    match lang
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.split('-').next().unwrap_or("").to_ascii_lowercase())
        .as_deref()
    {
        Some("fr") => "pg_catalog.french",
        Some("en") => "pg_catalog.english",
        Some("nl") => "pg_catalog.dutch",
        Some("de") => "pg_catalog.german",
        Some("es") => "pg_catalog.spanish",
        Some("it") => "pg_catalog.italian",
        Some("pt") => "pg_catalog.portuguese",
        _ => "pg_catalog.simple",
    }
}

#[derive(Clone, Debug, Default)]
pub struct SearchFilter {
    pub query: Option<String>,
    pub lang: Option<String>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub topic: Option<String>,
    pub geography: Option<String>,
    pub source_id: Option<String>,
    pub offset: i64,
}

impl SearchFilter {
    pub fn has_any_criteria(&self) -> bool {
        self.query.as_deref().is_some_and(|q| !q.trim().is_empty())
            || self.lang.is_some()
            || self.from.is_some()
            || self.to.is_some()
            || self.topic.is_some()
            || self.geography.is_some()
            || self.source_id.is_some()
    }
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub story_id: String,
    pub revision_id: String,
    pub title: String,
    pub language: String,
    pub format: ArticleFormat,
    pub kind: ArticleKind,
    pub topics: Vec<String>,
    pub geography: Vec<String>,
    pub edition_date: Option<NaiveDate>,
    pub updated_at: DateTime<Utc>,
    pub snippet: String,
    pub matched_translation_language: Option<String>,
    pub matched_translation_title: Option<String>,
    pub rank: f32,
}

#[derive(Clone, Debug)]
pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub has_more: bool,
    pub next_offset: Option<i64>,
    pub active_dictionary: &'static str,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct PublicSourceFacet {
    pub source_id: String,
    pub source_name: String,
}

fn resolve_tag_values(value: Option<&str>, tags: &[Tag]) -> Result<Option<Vec<String>>, AppError> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|id| {
            let tag = tags
                .iter()
                .find(|t| t.id.eq_ignore_ascii_case(id))
                .ok_or(AppError::Validation("Invalid search taxonomy filter."))?;
            let mut all = vec![tag.id.to_ascii_lowercase()];
            all.extend(tag.aliases.iter().map(|a| a.to_ascii_lowercase()));
            Ok(all)
        })
        .transpose()
}

/// Build a safe, plain-text snippet (never raw HTML) around the first matching query term.
pub fn build_plain_snippet(
    standfirst: Option<&str>,
    summary: Option<&str>,
    body: &[ContentBlock],
    query: Option<&str>,
) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(s) = standfirst.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(s);
    }
    if let Some(s) = summary.map(str::trim).filter(|s| !s.is_empty())
        && !parts.contains(&s)
    {
        parts.push(s);
    }
    for block in body {
        for text in block.texts() {
            let t = text.trim();
            if !t.is_empty() {
                parts.push(t);
            }
        }
    }
    if parts.is_empty() {
        return String::new();
    }
    let terms: Vec<String> = query
        .unwrap_or("")
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_ascii_lowercase()
        })
        .filter(|w| w.chars().count() >= 2)
        .take(8)
        .collect();
    let chosen = if !terms.is_empty() {
        parts
            .iter()
            .copied()
            .find(|p| {
                let lower = p.to_ascii_lowercase();
                terms.iter().any(|term| lower.contains(term.as_str()))
            })
            .unwrap_or(parts[0])
    } else {
        parts[0]
    };
    truncate_chars(chosen, 220)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for ch in text.chars() {
        if ch.is_control() {
            out.push(' ');
            continue;
        }
        if count >= max_chars {
            out.push('…');
            return out;
        }
        out.push(ch);
        count += 1;
    }
    out
}

pub async fn search_published(
    pool: &PgPool,
    filter: &SearchFilter,
    timezone: &str,
    taxonomy: &Taxonomy,
) -> Result<SearchPage, AppError> {
    let clean_query = filter
        .query
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty());
    if clean_query
        .is_some_and(|q| q.chars().count() > MAX_QUERY_CHARS || q.chars().any(char::is_control))
    {
        return Err(AppError::Validation(
            "Search query exceeds length or character bounds.",
        ));
    }
    if filter.offset < 0 || filter.offset > MAX_OFFSET {
        return Err(AppError::Validation("Invalid search pagination offset."));
    }
    if let (Some(from), Some(to)) = (filter.from, filter.to)
        && from > to
    {
        return Err(AppError::Validation("Start date must not follow end date."));
    }
    if let Some(src) = filter.source_id.as_deref().filter(|s| !s.is_empty())
        && !valid_id(src)
    {
        return Err(AppError::Validation("Invalid source filter."));
    }
    let clean_lang = filter
        .lang
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_ascii_lowercase);
    if let Some(lang) = &clean_lang
        && !matches!(
            lang.as_str(),
            "fr" | "en" | "nl" | "de" | "es" | "it" | "pt" | "simple"
        )
    {
        return Err(AppError::Validation("Unsupported search language filter."));
    }
    let topics = resolve_tag_values(filter.topic.as_deref(), &taxonomy.topics)?;
    let geography = resolve_tag_values(filter.geography.as_deref(), &taxonomy.geography)?;
    let dictionary = regconfig_name(clean_lang.as_deref().or(Some("fr")));

    #[derive(sqlx::FromRow)]
    struct RawHit {
        story_id: String,
        revision_id: String,
        title: String,
        standfirst: Option<String>,
        summary: Option<String>,
        body: Json<Vec<ContentBlock>>,
        language: String,
        format: String,
        kind: String,
        topics: Vec<String>,
        geography: Vec<String>,
        edition_date: Option<NaiveDate>,
        updated_at: DateTime<Utc>,
        matched_tr_lang: Option<String>,
        matched_tr_title: Option<String>,
        matched_tr_body: Option<Json<Vec<ContentBlock>>>,
        rank: f32,
    }

    // One deduplicated row per published story; matches original OR current-revision translations
    // using the GIN-indexed search_vector columns and websearch_to_tsquery (safe on malformed input).
    let rows: Vec<RawHit> = sqlx::query_as(
        r#"
        WITH q AS (
            SELECT
                CASE WHEN $1::text IS NULL THEN NULL
                     ELSE websearch_to_tsquery($2::regconfig, $1) END AS tsq_lang,
                CASE WHEN $1::text IS NULL THEN NULL
                     ELSE websearch_to_tsquery('pg_catalog.simple'::regconfig, $1) END AS tsq_simple
        )
        SELECT
            s.id AS story_id,
            s.revision_id,
            s.title,
            s.standfirst,
            s.summary,
            s.body,
            s.language,
            s.format,
            s.kind,
            s.topics,
            s.geography,
            ed.latest_edition_date AS edition_date,
            s.updated_at,
            tr.language AS matched_tr_lang,
            tr.title AS matched_tr_title,
            tr.body AS matched_tr_body,
            CASE WHEN $1::text IS NULL THEN 0.0::real
                 ELSE GREATEST(
                     COALESCE(ts_rank_cd(s.search_vector, q.tsq_lang), 0.0),
                     COALESCE(ts_rank_cd(s.search_vector, q.tsq_simple), 0.0),
                     COALESCE(tr.tr_rank, 0.0)
                 )::real
            END AS rank
        FROM news.public_stories s
        CROSS JOIN q
        LEFT JOIN LATERAL (
            SELECT MAX(e.edition_date) AS latest_edition_date
            FROM news.public_edition_entries ee
            JOIN news.public_editions e ON e.id = ee.edition_id
            WHERE ee.story_id = s.id AND e.publication_timezone = $3
        ) ed ON true
        LEFT JOIN LATERAL (
            SELECT
                t.language,
                t.title,
                t.body,
                GREATEST(
                    COALESCE(ts_rank_cd(t.search_vector, q.tsq_lang), 0.0),
                    COALESCE(ts_rank_cd(t.search_vector, q.tsq_simple), 0.0)
                )::real AS tr_rank
            FROM news.public_translations t
            WHERE t.source_revision_id = s.revision_id
              AND $1::text IS NOT NULL
              AND (t.search_vector @@ q.tsq_lang OR t.search_vector @@ q.tsq_simple)
              AND ($4::text IS NULL OR $4 = 'simple' OR lower(t.language) = $4)
            ORDER BY tr_rank DESC, t.number DESC
            LIMIT 1
        ) tr ON true
        WHERE
            (
                $1::text IS NULL
                OR s.search_vector @@ q.tsq_lang
                OR s.search_vector @@ q.tsq_simple
                OR tr.language IS NOT NULL
            )
            AND ($4::text IS NULL OR $4 = 'simple' OR lower(s.language) = $4 OR EXISTS (
                SELECT 1 FROM news.public_translations tl
                WHERE tl.source_revision_id = s.revision_id AND lower(tl.language) = $4
            ))
            AND ($5::date IS NULL OR ed.latest_edition_date >= $5)
            AND ($6::date IS NULL OR ed.latest_edition_date <= $6)
            AND ($7::text[] IS NULL OR EXISTS (
                SELECT 1 FROM unnest(s.topics) tag WHERE lower(btrim(tag)) = ANY($7)
            ))
            AND ($8::text[] IS NULL OR EXISTS (
                SELECT 1 FROM unnest(s.geography) tag WHERE lower(btrim(tag)) = ANY($8)
            ))
            AND ($9::text IS NULL OR EXISTS (
                SELECT 1 FROM news.public_citations c
                WHERE c.revision_id = s.revision_id AND c.source_id = $9
            ))
        ORDER BY rank DESC, ed.latest_edition_date DESC NULLS LAST, s.updated_at DESC, s.id ASC
        LIMIT $10 OFFSET $11
        "#,
    )
    .bind(clean_query)
    .bind(dictionary)
    .bind(timezone)
    .bind(clean_lang.as_deref())
    .bind(filter.from)
    .bind(filter.to)
    .bind(topics.as_deref())
    .bind(geography.as_deref())
    .bind(filter.source_id.as_deref().filter(|s| !s.is_empty()))
    .bind(PAGE_SIZE + 1)
    .bind(filter.offset)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::database("search_published", e))?;

    let has_more = rows.len() > PAGE_SIZE as usize;
    let mut hits = Vec::with_capacity(rows.len().min(PAGE_SIZE as usize));
    for row in rows.into_iter().take(PAGE_SIZE as usize) {
        let format: ArticleFormat = serde_json::from_value(serde_json::Value::String(row.format))
            .map_err(|_| AppError::InvalidData)?;
        let kind: ArticleKind = serde_json::from_value(serde_json::Value::String(row.kind))
            .map_err(|_| AppError::InvalidData)?;
        let snippet_body = row
            .matched_tr_body
            .as_ref()
            .map(|b| b.0.as_slice())
            .unwrap_or(row.body.0.as_slice());
        let snippet = build_plain_snippet(
            row.standfirst.as_deref(),
            row.summary.as_deref(),
            snippet_body,
            clean_query,
        );
        hits.push(SearchHit {
            story_id: row.story_id,
            revision_id: row.revision_id,
            title: row.title,
            language: row.language,
            format,
            kind,
            topics: row.topics,
            geography: row.geography,
            edition_date: row.edition_date,
            updated_at: row.updated_at,
            snippet,
            matched_translation_language: row.matched_tr_lang,
            matched_translation_title: row.matched_tr_title,
            rank: row.rank,
        });
    }
    let next_offset = if has_more && filter.offset + PAGE_SIZE <= MAX_OFFSET {
        Some(filter.offset + PAGE_SIZE)
    } else {
        None
    };
    Ok(SearchPage {
        hits,
        has_more,
        next_offset,
        active_dictionary: dictionary,
    })
}

/// Bounded list of cited public sources for search filtering (uses only `public_citations`).
pub async fn public_sources(pool: &PgPool) -> Result<Vec<PublicSourceFacet>, AppError> {
    sqlx::query_as(
        "SELECT DISTINCT source_id, source_name FROM news.public_citations ORDER BY source_name ASC LIMIT 100",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::database("search_sources", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_languages_explicitly_with_simple_fallback_and_safe_plain_snippets() {
        assert_eq!(regconfig_name(Some("fr")), "pg_catalog.french");
        assert_eq!(regconfig_name(Some("fr-BE")), "pg_catalog.french");
        assert_eq!(regconfig_name(Some("en")), "pg_catalog.english");
        assert_eq!(regconfig_name(Some("nl")), "pg_catalog.dutch");
        assert_eq!(regconfig_name(Some("de")), "pg_catalog.german");
        assert_eq!(regconfig_name(Some("es")), "pg_catalog.spanish");
        assert_eq!(regconfig_name(Some("ja")), "pg_catalog.simple");
        assert_eq!(regconfig_name(None), "pg_catalog.simple");

        let body = vec![
            ContentBlock::Paragraph {
                text: "Premier paragraphe neutre.".into(),
            },
            ContentBlock::Claim {
                id: "c1".into(),
                text: "Le réseau ferroviaire belge <script>alert(1)</script> s’étend en 2026."
                    .into(),
            },
        ];
        let snippet = build_plain_snippet(None, None, &body, Some("ferroviaire"));
        assert!(snippet.contains("ferroviaire"));
        // Plain text; HTML escaping happens in Askama template, never raw HTML injection.
        assert!(snippet.contains("<script>"));
    }
}
