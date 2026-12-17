use crate::{content::*, error::AppError};
use chrono::NaiveDate;
use sqlx::{PgPool, types::Json};

#[derive(Clone)]
pub struct Repository {
    pool: PgPool,
}
impl Repository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn story(&self, id: &str) -> Result<Revision, AppError> {
        check_id(id)?;
        let raw=sqlx::query_as::<_,RawRevision>("SELECT r.* FROM news.public_revisions r JOIN news.public_stories s ON s.revision_id=r.id WHERE s.id=$1")
            .bind(id).fetch_optional(&self.pool).await.map_err(|e|AppError::database("story",e))?;
        raw.ok_or(AppError::NotFound)?.try_into()
    }
    pub async fn revision(&self, id: &str) -> Result<Revision, AppError> {
        check_id(id)?;
        let raw =
            sqlx::query_as::<_, RawRevision>("SELECT * FROM news.public_revisions WHERE id=$1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| AppError::database("revision", e))?;
        raw.ok_or(AppError::NotFound)?.try_into()
    }
    /// Bounded archive query supporting optional date-range and section filters with keyset cursor.
    pub async fn archive_editions(
        &self,
        timezone: &str,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
        section: Option<&str>,
        cursor: Option<&EditionCursor>,
        size: PageSize,
    ) -> Result<ArchiveEditionPage, AppError> {
        check_timezone(timezone)?;
        if let Some(cursor) = cursor {
            check_id(&cursor.id)?;
        }
        if let (Some(f), Some(t)) = (from, to)
            && f > t
        {
            return Err(AppError::Validation("Start date must not follow end date."));
        }
        #[derive(sqlx::FromRow)]
        struct Row {
            id: String,
            edition_date: NaiveDate,
            publication_timezone: String,
            published_at: chrono::DateTime<chrono::Utc>,
            story_count: i64,
        }
        let mut rows: Vec<Row> = sqlx::query_as(
            "SELECT e.id, e.edition_date, e.publication_timezone, e.published_at, \
                    (SELECT COUNT(*)::bigint FROM news.public_edition_entries ee \
                     WHERE ee.edition_id = e.id AND NOT ee.withdrawn) AS story_count \
             FROM news.public_editions e \
             WHERE e.publication_timezone = $1 \
               AND ($2::date IS NULL OR e.edition_date >= $2) \
               AND ($3::date IS NULL OR e.edition_date <= $3) \
               AND ($4::text IS NULL OR EXISTS ( \
                   SELECT 1 FROM news.public_edition_entries ee \
                   WHERE ee.edition_id = e.id AND ee.section = $4 AND NOT ee.withdrawn \
               )) \
               AND ($5::date IS NULL OR (e.edition_date, e.id) < ($5, $6)) \
             ORDER BY e.edition_date DESC, e.id DESC \
             LIMIT $7",
        )
        .bind(timezone)
        .bind(from)
        .bind(to)
        .bind(section)
        .bind(cursor.map(|c| c.date))
        .bind(cursor.map(|c| c.id.as_str()))
        .bind(i64::from(size.get()) + 1)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::database("archive_editions", e))?;

        let has_more = rows.len() > size.get() as usize;
        rows.truncate(size.get() as usize);
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let summary = EditionSummary {
                id: row.id,
                edition_date: row.edition_date,
                publication_timezone: row.publication_timezone,
                published_at: row.published_at,
            };
            validate_edition(&summary)?;
            items.push(ArchiveEditionItem {
                edition: summary,
                story_count: row.story_count.max(0) as usize,
            });
        }
        let next = if has_more {
            items.last().map(|item| EditionCursor {
                date: item.edition.edition_date,
                id: item.edition.id.clone(),
            })
        } else {
            None
        };
        Ok(ArchiveEditionPage { items, next })
    }

    pub async fn editions(
        &self,
        timezone: &str,
        cursor: Option<&EditionCursor>,
        size: PageSize,
    ) -> Result<EditionPage, AppError> {
        check_timezone(timezone)?;
        if let Some(cursor) = cursor {
            check_id(&cursor.id)?;
        }
        let mut items=sqlx::query_as::<_,EditionSummary>("SELECT * FROM news.public_editions WHERE publication_timezone=$1 AND ($2::date IS NULL OR (edition_date,id)<($2,$3)) ORDER BY edition_date DESC,id DESC LIMIT $4")
            .bind(timezone).bind(cursor.map(|c|c.date)).bind(cursor.map(|c|c.id.as_str())).bind(i64::from(size.get())+1)
            .fetch_all(&self.pool).await.map_err(|e|AppError::database("editions",e))?;
        for item in &items {
            validate_edition(item)?;
        }
        let has_more = items.len() > size.get() as usize;
        items.truncate(size.get() as usize);
        let next = if has_more {
            items.last().map(|item| EditionCursor {
                date: item.edition_date,
                id: item.id.clone(),
            })
        } else {
            None
        };
        Ok(EditionPage { items, next })
    }
    pub async fn latest_edition(&self, timezone: &str) -> Result<Option<EditionSummary>, AppError> {
        Ok(self
            .editions(timezone, None, PageSize::new(1)?)
            .await?
            .items
            .into_iter()
            .next())
    }
    pub async fn edition(
        &self,
        date: NaiveDate,
        timezone: &str,
    ) -> Result<EditionSummary, AppError> {
        check_timezone(timezone)?;
        let item = sqlx::query_as::<_, EditionSummary>(
            "SELECT * FROM news.public_editions WHERE edition_date=$1 AND publication_timezone=$2",
        )
        .bind(date)
        .bind(timezone)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::database("edition", e))?
        .ok_or(AppError::NotFound)?;
        validate_edition(&item)?;
        Ok(item)
    }
    pub async fn edition_entries(&self, edition_id: &str) -> Result<Vec<EditionEntry>, AppError> {
        check_id(edition_id)?;
        if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM news.public_editions WHERE id=$1)",
        )
        .bind(edition_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| AppError::database("edition_exists", e))?
        {
            return Err(AppError::NotFound);
        }
        #[derive(sqlx::FromRow)]
        struct RawEntry {
            story_id: String,
            revision_id: String,
            section: String,
            position: i32,
            is_lead: bool,
            withdrawn: bool,
            revision: Option<Json<RawRevision>>,
        }
        let rows=sqlx::query_as::<_,RawEntry>("SELECT e.*,to_jsonb(r) AS revision FROM news.public_edition_entries e LEFT JOIN news.public_revisions r ON r.id=e.revision_id WHERE e.edition_id=$1 ORDER BY e.position,e.story_id LIMIT 201")
            .bind(edition_id).fetch_all(&self.pool).await.map_err(|e|AppError::database("edition_entries",e))?;
        if rows.len() > 200 {
            return Err(AppError::InvalidData);
        }
        rows.into_iter()
            .map(|row| {
                let revision = row
                    .revision
                    .map(|raw| Revision::try_from(raw.0))
                    .transpose()?;
                if !valid_id(&row.story_id)
                    || !valid_id(&row.revision_id)
                    || row.position < 0
                    || row.section.trim().is_empty()
                    || (row.withdrawn && revision.is_some())
                    || (!row.withdrawn && revision.is_none())
                    || revision
                        .as_ref()
                        .is_some_and(|r| r.id != row.revision_id || r.story_id != row.story_id)
                {
                    return Err(AppError::InvalidData);
                }
                Ok(EditionEntry {
                    story_id: row.story_id,
                    revision_id: row.revision_id,
                    section: row.section,
                    position: row.position,
                    is_lead: row.is_lead,
                    withdrawn: row.withdrawn,
                    revision,
                })
            })
            .collect()
    }
    pub async fn sources(&self, revision_id: &str) -> Result<Vec<SourceLink>, AppError> {
        check_id(revision_id)?;
        if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM news.public_revisions WHERE id=$1)",
        )
        .bind(revision_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| AppError::database("revision_exists", e))?
        {
            return Err(AppError::NotFound);
        }
        let rows=sqlx::query_as::<_,SourceLink>("SELECT DISTINCT source_id,source_name,original_url FROM news.public_citations WHERE revision_id=$1 ORDER BY source_id,original_url LIMIT 201")
            .bind(revision_id).fetch_all(&self.pool).await.map_err(|e|AppError::database("sources",e))?;
        if rows.len() > 200
            || rows.iter().any(|s| {
                !valid_id(&s.source_id)
                    || s.source_name.trim().is_empty()
                    || !safe_source_url(&s.original_url)
            })
        {
            return Err(AppError::InvalidData);
        }
        Ok(rows)
    }
    /// Privileged persistence API. Authentication/authorisation belongs to #15/#16.
    pub async fn draft_head(&self, id: &str) -> Result<DraftHead, AppError> {
        check_id(id)?;
        let head=sqlx::query_as::<_,DraftHead>("SELECT id,state,current_revision_id,published_revision_id,lock_version FROM news.stories WHERE id=$1")
            .bind(id).fetch_optional(&self.pool).await.map_err(|e|AppError::database("draft_head",e))?.ok_or(AppError::NotFound)?;
        if !valid_id(&head.id)
            || !matches!(
                head.state.as_str(),
                "draft" | "in_review" | "published" | "withdrawn"
            )
            || head.lock_version < 0
            || head
                .current_revision_id
                .as_ref()
                .is_some_and(|id| !valid_id(id))
            || head
                .published_revision_id
                .as_ref()
                .is_some_and(|id| !valid_id(id))
        {
            return Err(AppError::InvalidData);
        }
        Ok(head)
    }
    pub async fn create_draft(&self, input: DraftInput) -> Result<DraftHead, AppError> {
        check_id(&input.id)?;
        check_id(&input.actor_id)?;
        if input.title.trim().is_empty()
            || input.title.chars().count() > 500
            || !valid_language(&input.language)
            || !validate_blocks(&input.body)
        {
            return Err(AppError::Validation("Invalid draft content."));
        }
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::database("draft_begin", e))?;
        sqlx::query("INSERT INTO news.stories(id) VALUES ($1)")
            .bind(&input.id)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::database("draft_story", e))?;
        let revision:String=sqlx::query_scalar("INSERT INTO news.story_revisions(story_id,number,title,body,language,format,kind,actor_id) VALUES ($1,1,$2,$3,$4,$5,$6,$7) RETURNING id")
            .bind(&input.id).bind(&input.title).bind(Json(&input.body)).bind(&input.language).bind(input.format.as_str()).bind(input.kind.as_str()).bind(&input.actor_id)
            .fetch_one(&mut *tx).await.map_err(|e|AppError::database("draft_revision",e))?;
        sqlx::query("UPDATE news.stories SET current_revision_id=$1,lock_version=1 WHERE id=$2")
            .bind(&revision)
            .bind(&input.id)
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::database("draft_pointer", e))?;
        tx.commit()
            .await
            .map_err(|e| AppError::database("draft_commit", e))?;
        Ok(DraftHead {
            id: input.id,
            state: "draft".into(),
            current_revision_id: Some(revision),
            published_revision_id: None,
            lock_version: 1,
        })
    }
}

fn check_id(id: &str) -> Result<(), AppError> {
    if valid_id(id) {
        Ok(())
    } else {
        Err(AppError::Validation("Invalid identifier."))
    }
}
fn check_timezone(timezone: &str) -> Result<(), AppError> {
    timezone
        .parse::<chrono_tz::Tz>()
        .map(|_| ())
        .map_err(|_| AppError::Validation("Invalid publication timezone."))
}
fn validate_edition(item: &EditionSummary) -> Result<(), AppError> {
    if !valid_id(&item.id) || item.publication_timezone.parse::<chrono_tz::Tz>().is_err() {
        Err(AppError::InvalidData)
    } else {
        Ok(())
    }
}

impl Repository {
    pub async fn notices(
        &self,
        id: &str,
        before: Option<i64>,
        size: PageSize,
    ) -> Result<NoticePage, AppError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::database("public_notices_begin", e))?;
        let page = notices_in_tx(&mut tx, id, before, size).await?;
        tx.commit()
            .await
            .map_err(|e| AppError::database("public_notices_commit", e))?;
        Ok(page)
    }
    pub async fn is_withdrawn(&self, id: &str) -> Result<bool, AppError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::database("public_withdrawal_begin", e))?;
        let withdrawn = is_withdrawn_in_tx(&mut tx, id).await?;
        tx.commit()
            .await
            .map_err(|e| AppError::database("public_withdrawal_commit", e))?;
        Ok(withdrawn)
    }
    /// Consistent repeatable-read snapshot of a published edition, including whether
    /// any member story has since been corrected or withdrawn (with public withdrawal reason).
    pub(crate) async fn edition_snapshot(
        &self,
        date: NaiveDate,
        timezone: &str,
    ) -> Result<PublicEditionSnapshot, AppError> {
        check_timezone(timezone)?;
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::database("edition_snapshot_begin", e))?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::database("edition_snapshot_iso", e))?;
        let edition = sqlx::query_as::<_, EditionSummary>(
            "SELECT * FROM news.public_editions WHERE edition_date=$1 AND publication_timezone=$2",
        )
        .bind(date)
        .bind(timezone)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| AppError::database("edition", e))?
        .ok_or(AppError::NotFound)?;
        validate_edition(&edition)?;
        #[derive(sqlx::FromRow)]
        struct RawSnapshotEntry {
            story_id: String,
            revision_id: String,
            section: String,
            position: i32,
            is_lead: bool,
            withdrawn: bool,
            revision: Option<Json<RawRevision>>,
            current_revision_id: Option<String>,
        }
        let rows = sqlx::query_as::<_, RawSnapshotEntry>(
            "SELECT e.story_id,e.revision_id,e.section,e.position,e.is_lead,e.withdrawn,\
             to_jsonb(r) AS revision,ps.revision_id AS current_revision_id \
             FROM news.public_edition_entries e \
             LEFT JOIN news.public_revisions r ON r.id=e.revision_id \
             LEFT JOIN news.public_stories ps ON ps.id=e.story_id \
             WHERE e.edition_id=$1 ORDER BY e.position,e.story_id LIMIT 201",
        )
        .bind(&edition.id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| AppError::database("edition_snapshot_entries", e))?;
        if rows.len() > 200 {
            return Err(AppError::InvalidData);
        }
        let withdrawn_ids: Vec<String> = rows
            .iter()
            .filter(|r| r.withdrawn)
            .map(|r| r.story_id.clone())
            .collect();
        let withdrawal_reasons: std::collections::BTreeMap<String, String> =
            if withdrawn_ids.is_empty() {
                std::collections::BTreeMap::new()
            } else {
                let notice_rows: Vec<(String, String)> = sqlx::query_as(
                    "SELECT DISTINCT ON (story_id) story_id,public_reason \
                     FROM news.public_notices \
                     WHERE story_id=ANY($1) AND action='withdrawn' \
                     ORDER BY story_id,id DESC",
                )
                .bind(&withdrawn_ids)
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| AppError::database("edition_withdrawal_notices", e))?;
                notice_rows.into_iter().collect()
            };
        let active_rev_ids: Vec<String> = rows
            .iter()
            .filter(|r| !r.withdrawn)
            .map(|r| r.revision_id.clone())
            .collect();
        let mut citation_counts: std::collections::BTreeMap<String, (usize, usize)> =
            std::collections::BTreeMap::new();
        let mut translation_langs: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        if !active_rev_ids.is_empty() {
            let cit_rows: Vec<(String, i64, i64)> = sqlx::query_as(
                "SELECT revision_id, COUNT(DISTINCT source_id)::bigint, \
                 COUNT(DISTINCT CASE WHEN origin_state='documented' THEN origin_snapshot::text END)::bigint \
                 FROM news.public_citations WHERE revision_id = ANY($1) GROUP BY revision_id",
            )
            .bind(&active_rev_ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| AppError::database("edition_citation_counts", e))?;
            for (rev_id, outlets, origins) in cit_rows {
                citation_counts.insert(rev_id, (outlets.max(0) as usize, origins.max(0) as usize));
            }
            let lang_rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT DISTINCT source_revision_id, lower(language) \
                 FROM news.public_translations WHERE source_revision_id = ANY($1) \
                 ORDER BY source_revision_id, lower(language)",
            )
            .bind(&active_rev_ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| AppError::database("edition_translation_langs", e))?;
            for (rev_id, lang) in lang_rows {
                translation_langs.entry(rev_id).or_default().push(lang);
            }
        }
        let previous_edition: Option<NaiveDate> = sqlx::query_scalar(
            "SELECT MAX(edition_date) FROM news.public_editions \
             WHERE publication_timezone=$1 AND edition_date < $2",
        )
        .bind(timezone)
        .bind(date)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::database("edition_prev", e))?;
        let next_edition: Option<NaiveDate> = sqlx::query_scalar(
            "SELECT MIN(edition_date) FROM news.public_editions \
             WHERE publication_timezone=$1 AND edition_date > $2",
        )
        .bind(timezone)
        .bind(date)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| AppError::database("edition_next", e))?;
        let entries = rows
            .into_iter()
            .map(|row| {
                let revision = row
                    .revision
                    .map(|raw| Revision::try_from(raw.0))
                    .transpose()?;
                if !valid_id(&row.story_id)
                    || !valid_id(&row.revision_id)
                    || row.position < 0
                    || row.section.trim().is_empty()
                    || (row.withdrawn && revision.is_some())
                    || (!row.withdrawn && revision.is_none())
                    || revision
                        .as_ref()
                        .is_some_and(|r| r.id != row.revision_id || r.story_id != row.story_id)
                {
                    return Err(AppError::InvalidData);
                }
                let corrected = !row.withdrawn
                    && row
                        .current_revision_id
                        .as_deref()
                        .is_some_and(|cur| cur != row.revision_id);
                let withdrawal_reason = if row.withdrawn {
                    withdrawal_reasons.get(&row.story_id).cloned()
                } else {
                    None
                };
                let (source_count, origin_count) = citation_counts
                    .get(&row.revision_id)
                    .copied()
                    .unwrap_or((0, 0));
                let available_translations = translation_langs
                    .remove(&row.revision_id)
                    .unwrap_or_default();
                Ok(PublicEditionEntry {
                    story_id: row.story_id,
                    revision_id: row.revision_id,
                    section: row.section,
                    is_lead: row.is_lead,
                    corrected,
                    withdrawal_reason,
                    source_count,
                    origin_count,
                    available_translations,
                    revision,
                })
            })
            .collect::<Result<Vec<_>, AppError>>()?;
        tx.commit()
            .await
            .map_err(|e| AppError::database("edition_snapshot_commit", e))?;
        Ok(PublicEditionSnapshot {
            edition,
            entries,
            previous_edition,
            next_edition,
        })
    }
    /// Consistent repeatable-read snapshot for a public story page (withdrawn status,
    /// notices, current/requested revision, public citations, length report and translations).
    pub(crate) async fn story_snapshot(
        &self,
        id: &str,
        revision_id: Option<&str>,
        notices_before: Option<i64>,
        requested_lang: Option<&str>,
        policy: &crate::domain::EditorialPolicy,
    ) -> Result<PublicStorySnapshot, AppError> {
        check_id(id)?;
        if let Some(rev) = revision_id {
            check_id(rev)?;
        }
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::database("story_snapshot_begin", e))?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await
            .map_err(|e| AppError::database("story_snapshot_iso", e))?;
        let notices = notices_in_tx(&mut tx, id, notices_before, PageSize::new(20)?).await?;
        if is_withdrawn_in_tx(&mut tx, id).await? {
            tx.commit()
                .await
                .map_err(|e| AppError::database("story_snapshot_commit", e))?;
            return Ok(PublicStorySnapshot::Withdrawn { notices });
        }
        let current_revision_id: Option<String> =
            sqlx::query_scalar("SELECT revision_id FROM news.public_stories WHERE id=$1")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| AppError::database("story_current_rev", e))?;
        let raw = match revision_id {
            Some(rev) => {
                sqlx::query_as::<_, RawRevision>("SELECT * FROM news.public_revisions WHERE id=$1")
                    .bind(rev)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| AppError::database("revision", e))?
            }
            None => sqlx::query_as::<_, RawRevision>(
                "SELECT r.* FROM news.public_revisions r JOIN news.public_stories s ON s.revision_id=r.id WHERE s.id=$1",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| AppError::database("story", e))?,
        };
        let revision: Revision = raw.ok_or(AppError::NotFound)?.try_into()?;
        if revision.story_id != id {
            return Err(AppError::NotFound);
        }
        let evidence = crate::citations::public_in_tx(&mut tx, &revision).await?;
        let length = crate::length::public_report_in_tx(&mut tx, &revision, policy).await?;
        let variant = translations_in_tx(
            &mut tx,
            id,
            &revision,
            revision_id,
            requested_lang,
            &policy.default_language,
        )
        .await?;
        tx.commit()
            .await
            .map_err(|e| AppError::database("story_snapshot_commit", e))?;
        Ok(PublicStorySnapshot::Published {
            revision: Box::new(revision),
            current_revision_id,
            notices,
            evidence: Box::new(evidence),
            length: Box::new(length),
            variant: Box::new(variant),
        })
    }

    /// Public helper resolving consistent revision-aware language variants for a story.
    pub async fn story_variant(
        &self,
        story_id: &str,
        revision_id: Option<&str>,
        requested_lang: Option<&str>,
        policy: &crate::domain::EditorialPolicy,
    ) -> Result<crate::translations::ResolvedVariant, AppError> {
        match self
            .story_snapshot(story_id, revision_id, None, requested_lang, policy)
            .await?
        {
            PublicStorySnapshot::Published { variant, .. } => Ok(*variant),
            PublicStorySnapshot::Withdrawn { .. } => Err(AppError::NotFound),
        }
    }
}
pub struct ArchiveEditionItem {
    pub edition: EditionSummary,
    pub story_count: usize,
}
pub struct ArchiveEditionPage {
    pub items: Vec<ArchiveEditionItem>,
    pub next: Option<EditionCursor>,
}

pub(crate) struct PublicEditionEntry {
    pub story_id: String,
    pub revision_id: String,
    pub section: String,
    pub is_lead: bool,
    pub corrected: bool,
    pub withdrawal_reason: Option<String>,
    pub source_count: usize,
    pub origin_count: usize,
    pub available_translations: Vec<String>,
    pub revision: Option<Revision>,
}
pub(crate) struct PublicEditionSnapshot {
    pub edition: EditionSummary,
    pub entries: Vec<PublicEditionEntry>,
    pub previous_edition: Option<NaiveDate>,
    pub next_edition: Option<NaiveDate>,
}
pub(crate) enum PublicStorySnapshot {
    Withdrawn {
        notices: NoticePage,
    },
    Published {
        revision: Box<Revision>,
        current_revision_id: Option<String>,
        notices: NoticePage,
        evidence: Box<crate::citations::Report>,
        length: Box<crate::length::Report>,
        variant: Box<crate::translations::ResolvedVariant>,
    },
}
async fn translations_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    story_id: &str,
    active_revision: &Revision,
    revision_param: Option<&str>,
    requested_lang: Option<&str>,
    default_language: &str,
) -> Result<crate::translations::ResolvedVariant, AppError> {
    use crate::translations::{PublicTranslation, RawPublicTranslation, resolve_variant};
    let rows = sqlx::query_as::<_, RawPublicTranslation>(
        "SELECT t.id, t.source_revision_id, t.language, t.number, t.title, t.body, \
                t.disagreements, t.method, t.review_state, t.created_at, t.standfirst, t.summary \
         FROM news.public_translations t \
         WHERE t.story_id = $1 \
         ORDER BY t.created_at DESC, t.number DESC LIMIT 100",
    )
    .bind(story_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| AppError::database("public_translations", e))?;
    let mut current = Vec::new();
    let mut older = Vec::new();
    for raw in rows {
        let tr: PublicTranslation = raw.try_into()?;
        if tr.source_revision_id == active_revision.id {
            current.push(tr);
        } else {
            older.push(tr);
        }
    }
    Ok(resolve_variant(
        story_id,
        active_revision,
        revision_param,
        &current,
        &older,
        requested_lang,
        default_language,
    ))
}
async fn notices_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: &str,
    before: Option<i64>,
    size: PageSize,
) -> Result<NoticePage, AppError> {
    check_id(id)?;
    if before.is_some_and(|v| v <= 0) {
        return Err(AppError::Validation("Invalid notice cursor."));
    }
    let mut items:Vec<PublicationNotice>=sqlx::query_as("SELECT id,revision_id,action,public_reason,created_at FROM news.public_notices WHERE story_id=$1 AND ($2::bigint IS NULL OR id<$2) ORDER BY id DESC LIMIT $3")
        .bind(id).bind(before).bind(i64::from(size.get())+1).fetch_all(&mut **tx).await.map_err(|e|AppError::database("public_notices",e))?;
    if items.iter().any(|r| {
        r.id <= 0
            || !valid_id(&r.revision_id)
            || !matches!(r.action.as_str(), "published" | "corrected" | "withdrawn")
            || r.public_reason.trim().is_empty()
            || r.public_reason.chars().count() > 10000
    }) {
        return Err(AppError::InvalidData);
    }
    let more = items.len() > size.get() as usize;
    items.truncate(size.get() as usize);
    let next = if more {
        items.last().map(|r| r.id)
    } else {
        None
    };
    Ok(NoticePage { items, next })
}
async fn is_withdrawn_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: &str,
) -> Result<bool, AppError> {
    check_id(id)?;
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM news.public_notices n WHERE n.story_id=$1 AND n.action='withdrawn') AND NOT EXISTS(SELECT 1 FROM news.public_stories s WHERE s.id=$1)")
        .bind(id).fetch_one(&mut **tx).await.map_err(|e|AppError::database("public_withdrawal",e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, persistence};

    #[tokio::test]
    async fn an_unavailable_pool_is_not_an_empty_archive() {
        let config = Config::from_lookup(|key| {
            (key == "DATABASE_URL").then(|| "postgres://fixture:synthetic@127.0.0.1:1/news".into())
        })
        .unwrap();
        let pool = persistence::pool(&config);
        pool.close().await;
        let repository = Repository::new(pool);
        assert!(matches!(
            repository.latest_edition("Europe/Brussels").await,
            Err(AppError::Unavailable)
        ));
    }
}
