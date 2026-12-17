//! Public reader views for archive (#37), indexed multilingual search (#38, #24),
//! and deduplicated developing-story timelines (#39).

use super::*;
use crate::{
    search::{MAX_OFFSET, MAX_QUERY_CHARS, SearchFilter, public_sources, search_published},
    threads::{Cursor as ThreadCursor, Filter as ThreadFilter, Threads},
};
use chrono::{Datelike, NaiveDate};

struct SelectOption {
    id: String,
    label: String,
    selected: bool,
}

#[derive(Template)]
#[template(path = "archive.html")]
struct ArchivePage {
    masthead: String,
    title: String,
    theme: crate::theme::Theme,
    timezone: String,
    canonical: Option<String>,
    from_value: String,
    to_value: String,
    section_options: Vec<SelectOption>,
    has_filters: bool,
    message: Option<String>,
    months: Vec<ArchiveMonthGroup>,
    next: Option<String>,
}

struct ArchiveMonthGroup {
    key: String,
    label: String,
    editions: Vec<ArchiveEditionRow>,
}

struct ArchiveEditionRow {
    date: String,
    date_label: String,
    story_count: usize,
    published_iso: String,
    published_label: String,
}

#[derive(Template)]
#[template(path = "search.html")]
struct SearchPageView {
    masthead: String,
    title: String,
    theme: crate::theme::Theme,
    canonical: Option<String>,
    q_value: String,
    from_value: String,
    to_value: String,
    lang_options: Vec<SelectOption>,
    topic_options: Vec<SelectOption>,
    geo_options: Vec<SelectOption>,
    source_options: Vec<SelectOption>,
    has_criteria: bool,
    message: Option<String>,
    hits: Vec<SearchHitRow>,
    prev_href: Option<String>,
    next_href: Option<String>,
    active_dictionary: &'static str,
}

struct SearchHitRow {
    title: String,
    href: String,
    language: String,
    language_label: String,
    format_label: &'static str,
    kind_label: &'static str,
    edition_date: Option<String>,
    snippet: String,
    translation_match_note: Option<String>,
    translation_href: Option<String>,
}

#[derive(Template)]
#[template(path = "topics.html")]
struct TopicsPageView {
    masthead: String,
    title: String,
    theme: crate::theme::Theme,
    canonical: Option<String>,
    topic_options: Vec<SelectOption>,
    geo_options: Vec<SelectOption>,
    has_filters: bool,
    message: Option<String>,
    heads: Vec<TopicHeadRow>,
    next: Option<String>,
}

struct TopicHeadRow {
    thread_title: String,
    thread_href: String,
    head_title: String,
    head_story_href: String,
    state_label: &'static str,
    story_count: i64,
    edition_count: i64,
    update_label: String,
}

#[derive(Template)]
#[template(path = "thread.html")]
struct ThreadPageView {
    masthead: String,
    title: String,
    theme: crate::theme::Theme,
    canonical: Option<String>,
    state_label: &'static str,
    has_unknown_dates: bool,
    entries: Vec<TimelineEntryRow>,
    next: Option<String>,
}

struct TimelineEditionLink {
    label: String,
    href: String,
}

struct TimelineEntryRow {
    story_title: String,
    story_href: String,
    language: String,
    development_kind: &'static str,
    update_iso: Option<String>,
    update_label: String,
    editions: Vec<TimelineEditionLink>,
}

pub(super) fn french_month(month: u32) -> &'static str {
    match month {
        1 => "Janvier",
        2 => "Février",
        3 => "Mars",
        4 => "Avril",
        5 => "Mai",
        6 => "Juin",
        7 => "Juillet",
        8 => "Août",
        9 => "Septembre",
        10 => "Octobre",
        11 => "Novembre",
        12 => "Décembre",
        _ => "",
    }
}

pub(super) fn french_date(day: NaiveDate) -> String {
    format!(
        "{} {} {}",
        day.day(),
        french_month(day.month()).to_ascii_lowercase(),
        day.year()
    )
}

fn canonical_url(config: &Config, path: &str) -> String {
    format!(
        "{}{}",
        config.public_url.as_str().trim_end_matches('/'),
        path
    )
}

fn theme_from_query(config: &Config, query: &QueryValues) -> crate::theme::Theme {
    config.theme.with_query(
        query.0.get("paper").map(String::as_str),
        query.0.get("density").map(String::as_str),
        query.0.get("font").map(String::as_str),
    )
}

fn render_html<T: Template>(status: StatusCode, template: T) -> Response {
    match template.render() {
        Ok(html) => (status, Html(html)).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Page indisponible.").into_response(),
    }
}

fn optional_date(query: &QueryValues, key: &str) -> Result<Option<NaiveDate>, AppError> {
    match query.0.get(key).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(raw) => date(raw).map(Some),
    }
}

pub(super) async fn archive(
    State(state): State<AppState>,
    Extension(query): Extension<QueryValues>,
) -> Response {
    let result: Result<ArchivePage, AppError> = async {
        let cursor = match (query.0.get("before_date"), query.0.get("before_id")) {
            (None, None) => None,
            (Some(day), Some(id)) if valid_id(id) => Some(EditionCursor {
                date: date(day)?,
                id: id.clone(),
            }),
            _ => return Err(AppError::Validation("Invalid archive cursor.")),
        };
        let from = optional_date(&query, "from")?;
        let to = optional_date(&query, "to")?;
        let section = query
            .0
            .get("section")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        if let Some(sec) = section {
            let known = state.config.taxonomy.fallback.id == sec
                || state.config.taxonomy.sections.iter().any(|s| s.id == sec);
            if !known {
                return Err(AppError::Validation("Invalid archive section filter."));
            }
        }
        let zone = state
            .config
            .editorial
            .publication_timezone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| AppError::InvalidData)?;
        let repository = reader(&state).await?;
        let editions = repository
            .archive_editions(
                &state.config.editorial.publication_timezone,
                from,
                to,
                section,
                cursor.as_ref(),
                PageSize::new(20)?,
            )
            .await?;

        let mut base_pairs: Vec<(&str, String)> = Vec::new();
        if let Some(d) = from {
            base_pairs.push(("from", d.to_string()));
        }
        if let Some(d) = to {
            base_pairs.push(("to", d.to_string()));
        }
        if let Some(sec) = section {
            base_pairs.push(("section", sec.to_owned()));
        }

        let mut canonical_pairs = base_pairs.clone();
        if let Some(c) = &cursor {
            canonical_pairs.push(("before_date", c.date.to_string()));
            canonical_pairs.push(("before_id", c.id.clone()));
        }
        let path = if canonical_pairs.is_empty() {
            "/archive".to_owned()
        } else {
            let refs: Vec<(&str, &str)> = canonical_pairs
                .iter()
                .map(|(k, v)| (*k, v.as_str()))
                .collect();
            with_query("/archive", &refs)
        };

        let next = editions.next.map(|c| {
            let mut next_pairs = base_pairs.clone();
            next_pairs.push(("before_date", c.date.to_string()));
            next_pairs.push(("before_id", c.id));
            let refs: Vec<(&str, &str)> =
                next_pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
            with_query("/archive", &refs)
        });

        // Group deterministically by (year, month) while preserving descending edition order.
        let mut months: Vec<ArchiveMonthGroup> = Vec::new();
        for item in editions.items {
            let day = item.edition.edition_date;
            let key = format!("{:04}-{:02}", day.year(), day.month());
            let label = format!("{} {}", french_month(day.month()), day.year());
            let row = ArchiveEditionRow {
                date: day.to_string(),
                date_label: format!("Édition du {}", french_date(day)),
                story_count: item.story_count,
                published_iso: item.edition.published_at.to_rfc3339(),
                published_label: item
                    .edition
                    .published_at
                    .with_timezone(&zone)
                    .format("%Y-%m-%d %H:%M %Z")
                    .to_string(),
            };
            if months.last().is_some_and(|g| g.key == key) {
                months.last_mut().unwrap().editions.push(row);
            } else {
                months.push(ArchiveMonthGroup {
                    key,
                    label,
                    editions: vec![row],
                });
            }
        }

        let mut section_options: Vec<SelectOption> = state
            .config
            .taxonomy
            .sections
            .iter()
            .map(|s| SelectOption {
                id: s.id.clone(),
                label: s.label.clone(),
                selected: section == Some(s.id.as_str()),
            })
            .collect();
        section_options.push(SelectOption {
            id: state.config.taxonomy.fallback.id.clone(),
            label: state.config.taxonomy.fallback.label.clone(),
            selected: section == Some(state.config.taxonomy.fallback.id.as_str()),
        });

        let has_filters = from.is_some() || to.is_some() || section.is_some();
        let message = if months.is_empty() {
            Some(if has_filters {
                "Aucune édition publiée ne correspond à ces critères.".into()
            } else {
                "Aucune édition sur cette page d’archives.".into()
            })
        } else {
            None
        };

        Ok(ArchivePage {
            masthead: state.config.masthead.clone(),
            title: "Archives".into(),
            theme: theme_from_query(&state.config, &query),
            timezone: state.config.editorial.publication_timezone.clone(),
            canonical: Some(canonical_url(&state.config, &path)),
            from_value: from.map(|d| d.to_string()).unwrap_or_default(),
            to_value: to.map(|d| d.to_string()).unwrap_or_default(),
            section_options,
            has_filters,
            message,
            months,
            next,
        })
    }
    .await;

    match result {
        Ok(page) => render_html(StatusCode::OK, page),
        Err(err) => render(&state.config, Err(err)),
    }
}

pub(super) async fn search(
    State(state): State<AppState>,
    Extension(query): Extension<QueryValues>,
) -> Response {
    let result: Result<SearchPageView, AppError> = async {
        let q = query
            .0
            .get("q")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if q.as_deref()
            .is_some_and(|s| s.chars().count() > MAX_QUERY_CHARS || s.chars().any(char::is_control))
        {
            return Err(AppError::Validation("Search query too long."));
        }
        let from = optional_date(&query, "from")?;
        let to = optional_date(&query, "to")?;
        let offset = match query
            .0
            .get("offset")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            None => 0,
            Some(raw) => {
                let parsed = raw
                    .parse::<i64>()
                    .map_err(|_| AppError::Validation("Invalid search offset."))?;
                if !(0..=MAX_OFFSET).contains(&parsed) {
                    return Err(AppError::Validation("Search offset out of bounds."));
                }
                parsed
            }
        };
        let lang = query
            .0
            .get("lang")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let topic = query
            .0
            .get("topic")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let geography = query
            .0
            .get("geo")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let source_id = query
            .0
            .get("source")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        let filter = SearchFilter {
            query: q.clone(),
            lang: lang.clone(),
            from,
            to,
            topic: topic.clone(),
            geography: geography.clone(),
            source_id: source_id.clone(),
            offset,
        };

        let _ = reader(&state).await?;
        let sources = public_sources(&state.pool).await?;
        let search_page = search_published(
            &state.pool,
            &filter,
            &state.config.editorial.publication_timezone,
            &state.config.taxonomy,
        )
        .await?;

        let mut base_pairs: Vec<(&str, String)> = Vec::new();
        if let Some(val) = &q {
            base_pairs.push(("q", val.clone()));
        }
        if let Some(val) = &lang {
            base_pairs.push(("lang", val.clone()));
        }
        if let Some(val) = &topic {
            base_pairs.push(("topic", val.clone()));
        }
        if let Some(val) = &geography {
            base_pairs.push(("geo", val.clone()));
        }
        if let Some(val) = &source_id {
            base_pairs.push(("source", val.clone()));
        }
        if let Some(val) = from {
            base_pairs.push(("from", val.to_string()));
        }
        if let Some(val) = to {
            base_pairs.push(("to", val.to_string()));
        }
        let make_href = |off: i64| -> String {
            let mut pairs = base_pairs.clone();
            if off > 0 {
                pairs.push(("offset", off.to_string()));
            }
            if pairs.is_empty() {
                "/recherche".to_owned()
            } else {
                let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
                with_query("/recherche", &refs)
            }
        };
        let prev_href = (offset > 0).then(|| make_href((offset - crate::search::PAGE_SIZE).max(0)));
        let next_href = search_page.next_offset.map(&make_href);

        let hits: Vec<SearchHitRow> = search_page
            .hits
            .into_iter()
            .map(|h| {
                let href = path_segment("story", &h.story_id);
                let (translation_match_note, translation_href) = match (
                    h.matched_translation_language.as_deref(),
                    h.matched_translation_title.as_deref(),
                ) {
                    (Some(tr_lang), Some(tr_title)) => (
                        Some(format!(
                            "Correspondance dans la traduction ({}) : {}",
                            crate::translations::language_label_fr(tr_lang),
                            tr_title
                        )),
                        Some(with_query(&href, &[("lang", tr_lang)])),
                    ),
                    _ => (None, None),
                };
                SearchHitRow {
                    title: h.title,
                    href,
                    language_label: crate::translations::language_label_fr(&h.language),
                    language: h.language,
                    format_label: format_label(h.format),
                    kind_label: kind_label(h.kind),
                    edition_date: h.edition_date.map(|d| d.to_string()),
                    snippet: h.snippet,
                    translation_match_note,
                    translation_href,
                }
            })
            .collect();

        let lang_options = [
            ("fr", "Français"),
            ("en", "Anglais"),
            ("nl", "Néerlandais"),
            ("de", "Allemand"),
            ("es", "Espagnol"),
            ("it", "Italien"),
            ("pt", "Portugais"),
            ("simple", "Simple (sans racinisation)"),
        ]
        .into_iter()
        .map(|(id, label)| SelectOption {
            id: id.into(),
            label: label.into(),
            selected: lang.as_deref() == Some(id),
        })
        .collect();

        let topic_options = state
            .config
            .taxonomy
            .topics
            .iter()
            .map(|t| SelectOption {
                id: t.id.clone(),
                label: t.label.clone(),
                selected: topic.as_deref() == Some(t.id.as_str()),
            })
            .collect();
        let geo_options = state
            .config
            .taxonomy
            .geography
            .iter()
            .map(|g| SelectOption {
                id: g.id.clone(),
                label: g.label.clone(),
                selected: geography.as_deref() == Some(g.id.as_str()),
            })
            .collect();
        let source_options = sources
            .into_iter()
            .map(|s| SelectOption {
                selected: source_id.as_deref() == Some(s.source_id.as_str()),
                id: s.source_id,
                label: s.source_name,
            })
            .collect();

        let has_criteria = filter.has_any_criteria();
        let message = if hits.is_empty() {
            Some(if has_criteria {
                "Aucun article publié ne correspond à votre recherche.".into()
            } else {
                "Aucun article publié n’est encore disponible dans l’index.".into()
            })
        } else {
            None
        };

        Ok(SearchPageView {
            masthead: state.config.masthead.clone(),
            title: "Recherche".into(),
            theme: theme_from_query(&state.config, &query),
            canonical: Some(canonical_url(&state.config, "/recherche")),
            q_value: q.unwrap_or_default(),
            from_value: from.map(|d| d.to_string()).unwrap_or_default(),
            to_value: to.map(|d| d.to_string()).unwrap_or_default(),
            lang_options,
            topic_options,
            geo_options,
            source_options,
            has_criteria,
            message,
            hits,
            prev_href,
            next_href,
            active_dictionary: search_page.active_dictionary,
        })
    }
    .await;

    match result {
        Ok(page) => render_html(StatusCode::OK, page),
        Err(err) => render(&state.config, Err(err)),
    }
}

pub(super) async fn topics(
    State(state): State<AppState>,
    Extension(query): Extension<QueryValues>,
) -> Response {
    let result: Result<TopicsPageView, AppError> = async {
        let _ = reader(&state).await?;
        let topic = query
            .0
            .get("topic")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let geography = query
            .0
            .get("geo")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let cursor = match query.0.get("after_id").filter(|s| !s.is_empty()) {
            None => None,
            Some(id) => {
                if !valid_id(id) {
                    return Err(AppError::Validation("Invalid thread cursor."));
                }
                let update_at = match query.0.get("after_at").filter(|s| !s.is_empty()) {
                    None => None,
                    Some(raw) => Some(
                        chrono::DateTime::parse_from_rfc3339(raw)
                            .map(|dt| dt.with_timezone(&chrono::Utc))
                            .map_err(|_| {
                                AppError::Validation("Invalid thread cursor timestamp.")
                            })?,
                    ),
                };
                Some(ThreadCursor {
                    update_at,
                    id: id.clone(),
                })
            }
        };
        let zone = state
            .config
            .editorial
            .publication_timezone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| AppError::InvalidData)?;
        let threads = Threads::new(state.pool.clone());
        let page = threads
            .heads(
                &ThreadFilter {
                    topic: topic.clone(),
                    geography: geography.clone(),
                    language: None,
                    state: None,
                },
                cursor.as_ref(),
                PageSize::new(20)?,
                &state.config.taxonomy,
            )
            .await?;

        let heads: Vec<TopicHeadRow> = page
            .items
            .into_iter()
            .map(|h| TopicHeadRow {
                thread_href: path_segment("sujets", &h.thread_id),
                thread_title: h.thread_title,
                head_story_href: path_segment("story", &h.head_story_id),
                head_title: h.head_title,
                state_label: if h.state == "active" {
                    "En cours"
                } else {
                    "Clôturé"
                },
                story_count: h.public_story_count,
                edition_count: h.edition_count,
                update_label: match h.update_at {
                    Some(dt) => format!(
                        "Dernier développement : {}",
                        dt.with_timezone(&zone).format("%Y-%m-%d %H:%M %Z")
                    ),
                    None => "Date de mise à jour inconnue".into(),
                },
            })
            .collect();

        let next = page.next.map(|c| {
            let mut pairs: Vec<(&str, String)> = vec![("after_id", c.id)];
            if let Some(dt) = c.update_at {
                pairs.push(("after_at", dt.to_rfc3339()));
            }
            if let Some(t) = &topic {
                pairs.push(("topic", t.clone()));
            }
            if let Some(g) = &geography {
                pairs.push(("geo", g.clone()));
            }
            let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
            with_query("/sujets", &refs)
        });

        let topic_options = state
            .config
            .taxonomy
            .topics
            .iter()
            .map(|t| SelectOption {
                id: t.id.clone(),
                label: t.label.clone(),
                selected: topic.as_deref() == Some(t.id.as_str()),
            })
            .collect();
        let geo_options = state
            .config
            .taxonomy
            .geography
            .iter()
            .map(|g| SelectOption {
                id: g.id.clone(),
                label: g.label.clone(),
                selected: geography.as_deref() == Some(g.id.as_str()),
            })
            .collect();
        let has_filters = topic.is_some() || geography.is_some();
        let message = if heads.is_empty() {
            Some(if has_filters {
                "Aucun sujet suivi ne correspond à ces filtres.".into()
            } else {
                "Aucun sujet suivi publié pour le moment.".into()
            })
        } else {
            None
        };

        Ok(TopicsPageView {
            masthead: state.config.masthead.clone(),
            title: "Sujets suivis".into(),
            theme: theme_from_query(&state.config, &query),
            canonical: Some(canonical_url(&state.config, "/sujets")),
            topic_options,
            geo_options,
            has_filters,
            message,
            heads,
            next,
        })
    }
    .await;

    match result {
        Ok(page) => render_html(StatusCode::OK, page),
        Err(err) => render(&state.config, Err(err)),
    }
}

pub(super) async fn thread_detail(
    State(state): State<AppState>,
    Extension(query): Extension<QueryValues>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let result: Result<Response, AppError> = async {
        let Path(id) = path.map_err(|_| AppError::Validation("Invalid path."))?;
        if !valid_id(&id) {
            return Err(AppError::Validation("Invalid thread ID."));
        }
        let cursor = match query.0.get("after_id").filter(|s| !s.is_empty()) {
            None => None,
            Some(cid) => {
                if !valid_id(cid) {
                    return Err(AppError::Validation("Invalid timeline cursor."));
                }
                let update_at = match query.0.get("after_at").filter(|s| !s.is_empty()) {
                    None => None,
                    Some(raw) => Some(
                        chrono::DateTime::parse_from_rfc3339(raw)
                            .map(|dt| dt.with_timezone(&chrono::Utc))
                            .map_err(|_| {
                                AppError::Validation("Invalid timeline cursor timestamp.")
                            })?,
                    ),
                };
                Some(ThreadCursor {
                    update_at,
                    id: cid.clone(),
                })
            }
        };
        let _ = reader(&state).await?;
        let threads = Threads::new(state.pool.clone());
        let page = threads
            .timeline(&id, cursor.as_ref(), PageSize::new(20)?)
            .await?;
        let first = page.items.first().ok_or(AppError::NotFound)?;
        let canonical_id = first.thread_id.clone();

        // Redirect merged/alias thread IDs cleanly to their canonical active thread URL.
        if canonical_id != id {
            let target = path_segment("sujets", &canonical_id);
            return Ok((
                StatusCode::MOVED_PERMANENTLY,
                [(
                    header::LOCATION,
                    HeaderValue::from_str(&target).map_err(|_| AppError::InvalidData)?,
                )],
            )
                .into_response());
        }

        let thread_title = first.thread_title.clone();
        let state_label = if first.state == "active" {
            "Sujet en cours"
        } else {
            "Sujet clôturé"
        };
        let zone = state
            .config
            .editorial
            .publication_timezone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| AppError::InvalidData)?;

        // Batch-load edition appearances and public correction notices (zero N+1).
        let story_ids: Vec<String> = page.items.iter().map(|m| m.story_id.clone()).collect();
        let ed_rows: Vec<(String, String, NaiveDate)> = sqlx::query_as(
            "SELECT ee.story_id, ee.revision_id, e.edition_date \
             FROM news.public_edition_entries ee \
             JOIN news.public_editions e ON e.id = ee.edition_id \
             WHERE ee.story_id = ANY($1) AND NOT ee.withdrawn AND e.publication_timezone = $2 \
             ORDER BY e.edition_date DESC LIMIT 200",
        )
        .bind(&story_ids)
        .bind(&state.config.editorial.publication_timezone)
        .fetch_all(&state.pool)
        .await
        .map_err(|e| AppError::database("thread_editions", e))?;
        let corrected_ids: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT story_id FROM news.public_notices \
             WHERE story_id = ANY($1) AND action = 'corrected'",
        )
        .bind(&story_ids)
        .fetch_all(&state.pool)
        .await
        .map_err(|e| AppError::database("thread_corrections", e))?;
        let corrected_set: std::collections::BTreeSet<String> = corrected_ids.into_iter().collect();

        let mut editions_by_story: std::collections::BTreeMap<String, Vec<(String, NaiveDate)>> =
            std::collections::BTreeMap::new();
        for (sid, rev_id, ed_date) in ed_rows {
            editions_by_story
                .entry(sid)
                .or_default()
                .push((rev_id, ed_date));
        }

        let mut has_unknown_dates = false;
        let entries: Vec<TimelineEntryRow> = page
            .items
            .into_iter()
            .map(|m| {
                let (update_iso, update_label) = match m.update_at {
                    Some(dt) => (
                        Some(dt.to_rfc3339()),
                        dt.with_timezone(&zone)
                            .format("%Y-%m-%d %H:%M %Z")
                            .to_string(),
                    ),
                    None => {
                        has_unknown_dates = true;
                        (None, "Date de développement inconnue".into())
                    }
                };
                let ed_list = editions_by_story.remove(&m.story_id).unwrap_or_default();
                let unique_revs: std::collections::BTreeSet<&str> =
                    ed_list.iter().map(|(r, _)| r.as_str()).collect();
                let development_kind = if corrected_set.contains(&m.story_id) {
                    "Développement corrigé"
                } else if ed_list.len() > 1 && unique_revs.len() == 1 {
                    "Republication inchangée"
                } else {
                    "Nouveau développement"
                };
                let editions = ed_list
                    .into_iter()
                    .map(|(_rev, day)| TimelineEditionLink {
                        label: format!("Édition du {}", day),
                        href: format!("/edition/{day}"),
                    })
                    .collect();
                TimelineEntryRow {
                    story_href: path_segment("story", &m.story_id),
                    story_title: m.story_title,
                    language: m.language,
                    development_kind,
                    update_iso,
                    update_label,
                    editions,
                }
            })
            .collect();

        let base = path_segment("sujets", &canonical_id);
        let next = page.next.map(|c| {
            let mut pairs: Vec<(&str, String)> = vec![("after_id", c.id)];
            if let Some(dt) = c.update_at {
                pairs.push(("after_at", dt.to_rfc3339()));
            }
            let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (*k, v.as_str())).collect();
            with_query(&base, &refs)
        });

        Ok(render_html(
            StatusCode::OK,
            ThreadPageView {
                masthead: state.config.masthead.clone(),
                title: thread_title,
                theme: theme_from_query(&state.config, &query),
                canonical: Some(canonical_url(&state.config, &base)),
                state_label,
                has_unknown_dates,
                entries,
                next,
            },
        ))
    }
    .await;

    match result {
        Ok(resp) => resp,
        Err(err) => render(&state.config, Err(err)),
    }
}
