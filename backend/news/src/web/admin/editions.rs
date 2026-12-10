//! Protected native edition composition and publisher-only transactional publication UI.
use super::super::{AppState, QueryValues, date, path_segment, render, with_query};
use super::editor::strict_encoding;
use crate::{
    auth::{Permission, Role, Session},
    content::{ArticleFormat, ArticleKind, valid_id},
    editions::{
        MAX_STORIES, Preview,
        drafts::{Choice, Cursor, Drafts, EntryInput, Filter},
    },
    editorial::PublicState,
    error::AppError,
};
use askama::Template;
use axum::{
    Extension, Router,
    extract::{Path, RawForm, State, rejection::RawFormRejection},
    http::StatusCode,
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use chrono::NaiveDate;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

struct CardRow {
    edition_date: String,
    publication_timezone: String,
    state_label: &'static str,
    story_count: i64,
    lock_version: i64,
    href: String,
    public_href: Option<String>,
}
struct SectionOption {
    id: String,
    label: String,
}
struct SelectionRow {
    story_id: String,
    revision_id: String,
    section: String,
    expected_story_version: i64,
    is_lead: bool,
    title: String,
    words: Option<u32>,
    meta_label: String,
    status_label: String,
    can_refresh: bool,
    current_version: i64,
}
struct ChoiceRow {
    id: String,
    title: String,
    section_label: String,
    format_label: &'static str,
    language: String,
    lock_version: i64,
    state_label: &'static str,
    can_add: bool,
}
struct HistoryRow {
    created_at: String,
    action: &'static str,
    lock_version: i64,
    actor_id: String,
    reason: String,
}
struct DetailView {
    edition_date: String,
    publication_timezone: String,
    state_label: &'static str,
    is_draft: bool,
    lock_version: i64,
    form_version: i64,
    public_href: Option<String>,
    action: String,
    publish_action: String,
    item_count: usize,
    min_stories: u32,
    max_stories: u32,
    target_minutes: u32,
    total_words: u64,
    estimated_minutes: Option<u64>,
    approximate_articles: usize,
    has_approximate: bool,
    warnings: Vec<String>,
    saved_warnings: Vec<String>,
    sections: Vec<SectionOption>,
    rows: Vec<SelectionRow>,
    reason: String,
    publish_reason: String,
    confirm_warnings: bool,
    choices: Vec<ChoiceRow>,
    choices_after: String,
    choices_next: Option<String>,
    history: Vec<HistoryRow>,
    history_next: Option<String>,
}
#[derive(Template)]
#[template(path = "editions.html")]
struct View {
    masthead: String,
    username: String,
    csrf: String,
    publisher: bool,
    title: String,
    message: Option<String>,
    timezone: String,
    cards: Vec<CardRow>,
    next: Option<String>,
    create_date: String,
    create_reason: String,
    detail: Option<DetailView>,
}
#[derive(Default)]
struct ComposeForm {
    version: i64,
    rows: Vec<EntryInput>,
    lead: Option<String>,
    reason: String,
    choices_after: String,
    intent: String,
}
#[derive(Default)]
struct PublishForm {
    version: i64,
    reason: String,
    confirm_warnings: bool,
}

fn service(state: &AppState) -> Result<Drafts, AppError> {
    Ok(Drafts::new(
        state.editor_pool.clone().ok_or(AppError::Unavailable)?,
        Arc::new(state.config.editorial.clone()),
        Arc::new(state.config.taxonomy.clone()),
    ))
}
fn edition_route(id: &str) -> String {
    format!("/admin{}", path_segment("editions", id))
}
fn format_label(format: ArticleFormat) -> &'static str {
    match format {
        ArticleFormat::Brief => "Brève",
        ArticleFormat::Standard => "Article",
        ArticleFormat::Analysis => "Analyse",
    }
}
fn kind_label(kind: ArticleKind) -> &'static str {
    match kind {
        ArticleKind::Reporting => "Reportage",
        ArticleKind::Analysis => "Analyse",
        ArticleKind::Opinion => "Opinion",
        ArticleKind::AutomatedSummary => "Résumé automatisé",
        ArticleKind::LegacySummary => "Résumé historique",
        ArticleKind::LegacySynthesis => "Synthèse historique",
    }
}
fn state_label(state: PublicState) -> &'static str {
    match state {
        PublicState::Draft => "Brouillon privé",
        PublicState::InReview => "Privé (en relecture)",
        PublicState::Published => "Publié",
        PublicState::Withdrawn => "Retiré",
    }
}
fn edition_state_label(state: &str) -> &'static str {
    match state {
        "published" => "Publiée (instantané immuable)",
        _ => "Brouillon privé",
    }
}
fn action_label(action: &str) -> &'static str {
    match action {
        "created" => "Création",
        "saved" => "Enregistrement",
        "published" => "Publication",
        _ => "Action",
    }
}
fn section_options(state: &AppState) -> Vec<SectionOption> {
    let mut out: Vec<SectionOption> = state
        .config
        .taxonomy
        .sections
        .iter()
        .map(|s| SectionOption {
            id: s.id.clone(),
            label: s.label.clone(),
        })
        .collect();
    out.push(SectionOption {
        id: state.config.taxonomy.fallback.id.clone(),
        label: state.config.taxonomy.fallback.label.clone(),
    });
    out
}
fn section_label<'a>(state: &'a AppState, id: &'a str) -> &'a str {
    if state.config.taxonomy.fallback.id == id {
        return &state.config.taxonomy.fallback.label;
    }
    state
        .config
        .taxonomy
        .sections
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.label.as_str())
        .unwrap_or(id)
}
fn stamp(state: &AppState, value: chrono::DateTime<chrono::Utc>) -> String {
    let zone = state
        .config
        .editorial
        .publication_timezone
        .parse::<chrono_tz::Tz>()
        .expect("validated publication timezone");
    value
        .with_timezone(&zone)
        .format("%d/%m/%Y %H:%M %Z")
        .to_string()
}
fn base_view(state: &AppState, session: &Session, title: impl Into<String>) -> View {
    View {
        masthead: state.config.masthead.clone(),
        username: session.principal().id().into(),
        csrf: session.csrf().into(),
        publisher: session.principal().role() == Role::Publisher,
        title: title.into(),
        message: None,
        timezone: state.config.editorial.publication_timezone.clone(),
        cards: vec![],
        next: None,
        create_date: String::new(),
        create_reason: String::new(),
        detail: None,
    }
}
fn respond(view: View, status: StatusCode) -> Response {
    match view.render() {
        Ok(html) => (status, Html(html)).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
fn fail(state: &AppState, error: AppError) -> Response {
    render(&state.config, Err(error))
}
fn parse_raw_pairs(
    raw: Result<RawForm, RawFormRejection>,
) -> Result<BTreeMap<String, String>, AppError> {
    let RawForm(bytes) = raw.map_err(|_| AppError::Validation("Formulaire d’édition invalide."))?;
    if !strict_encoding(&bytes) {
        return Err(AppError::Validation("Encodage du formulaire invalide."));
    }
    let mut map = BTreeMap::new();
    for (k, v) in url::form_urlencoded::parse(&bytes) {
        if map.insert(k.into_owned(), v.into_owned()).is_some() {
            return Err(AppError::Validation("Champ de formulaire en double."));
        }
    }
    map.remove("csrf").ok_or(AppError::Forbidden)?;
    Ok(map)
}
fn parse_compose(raw: Result<RawForm, RawFormRejection>) -> Result<ComposeForm, AppError> {
    let mut map = parse_raw_pairs(raw)?;
    let version = map
        .remove("version")
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v >= 0)
        .ok_or(AppError::Validation("Version d’édition invalide."))?;
    let count = map
        .remove("rows")
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n <= MAX_STORIES)
        .ok_or(AppError::Validation("Nombre de lignes d’édition invalide."))?;
    let lead = map
        .remove("lead")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let reason = map.remove("reason").unwrap_or_default();
    let choices_after = map.remove("choices_after").unwrap_or_default();
    let intent = map.remove("intent").unwrap_or_else(|| "save".into());
    let mut rows = Vec::with_capacity(count);
    for i in 0..count {
        let story_id = map
            .remove(&format!("story_{i}"))
            .ok_or(AppError::Validation("Article manquant dans le formulaire."))?;
        let revision_id = map
            .remove(&format!("revision_{i}"))
            .ok_or(AppError::Validation(
                "Révision manquante dans le formulaire.",
            ))?;
        let section = map
            .remove(&format!("section_{i}"))
            .ok_or(AppError::Validation(
                "Rubrique manquante dans le formulaire.",
            ))?;
        let expected_story_version = map
            .remove(&format!("story_version_{i}"))
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| *v >= 0)
            .ok_or(AppError::Validation("Version d’article invalide."))?;
        rows.push(EntryInput {
            story_id,
            revision_id,
            section,
            expected_story_version,
        });
    }
    if !map.is_empty() {
        return Err(AppError::Validation("Champ de formulaire inconnu."));
    }
    Ok(ComposeForm {
        version,
        rows,
        lead,
        reason,
        choices_after,
        intent,
    })
}

async fn board_view(
    state: &AppState,
    session: &Session,
    filter_key: &str,
    cursor: Option<&Cursor>,
    create_date: String,
    create_reason: String,
    message: Option<String>,
) -> Result<View, AppError> {
    let filter = match filter_key {
        "drafts" => Filter::Drafts,
        "all" => Filter::All,
        _ => return Err(AppError::Validation("Filtre d’édition inconnu.")),
    };
    let page = service(state)?.cards(session, filter, cursor).await?;
    let mut v = base_view(state, session, "Éditions");
    v.message = message;
    v.create_date = create_date;
    v.create_reason = create_reason;
    v.cards = page
        .items
        .into_iter()
        .map(|c| CardRow {
            public_href: (c.state == "published").then(|| format!("/edition/{}", c.edition_date)),
            edition_date: c.edition_date.to_string(),
            publication_timezone: c.publication_timezone,
            state_label: edition_state_label(&c.state),
            story_count: c.story_count,
            lock_version: c.lock_version,
            href: edition_route(&c.id),
        })
        .collect();
    v.next = page.next.map(|c| {
        with_query(
            "/admin/editions",
            &[
                ("filter", filter_key),
                ("before_date", &c.date.to_string()),
                ("before_id", &c.id),
            ],
        )
    });
    Ok(v)
}

#[allow(clippy::too_many_arguments)]
async fn detail_view(
    state: &AppState,
    session: &Session,
    id: &str,
    history_before: Option<i64>,
    own: Option<&ComposeForm>,
    own_preview: Option<Preview>,
    publish_own: Option<&PublishForm>,
    message: Option<String>,
) -> Result<View, AppError> {
    let drafts = service(state)?;
    let stored = drafts.get(session, id).await?;
    let saved_warnings: Vec<String> = stored
        .preview
        .warnings
        .iter()
        .map(|w| w.message.clone())
        .collect();
    let (form_version, entries, lead, reason, choices_after, active_preview) = match own {
        Some(f) => (
            f.version,
            f.rows.clone(),
            f.lead.clone(),
            f.reason.clone(),
            f.choices_after.clone(),
            own_preview.unwrap_or(stored.preview),
        ),
        None => {
            let lead = stored
                .entries
                .iter()
                .find(|e| e.is_lead)
                .map(|e| e.story_id.clone());
            let entries = stored
                .entries
                .iter()
                .map(|e| EntryInput {
                    story_id: e.story_id.clone(),
                    revision_id: e.revision_id.clone(),
                    section: e.section.clone(),
                    expected_story_version: e.prepared_story_version.unwrap_or(0),
                })
                .collect();
            (
                stored.head.lock_version,
                entries,
                lead,
                String::new(),
                String::new(),
                stored.preview,
            )
        }
    };
    let mut keep_set = BTreeSet::new();
    let mut keep = Vec::new();
    for entry in &entries {
        if valid_id(&entry.story_id)
            && keep_set.insert(entry.story_id.clone())
            && keep.len() < MAX_STORIES
        {
            keep.push(entry.story_id.clone());
        }
    }
    let after_opt =
        (!choices_after.is_empty() && valid_id(&choices_after)).then_some(choices_after.as_str());
    let choices = drafts.story_choices(session, after_opt, &keep).await?;
    let choice_map: BTreeMap<&str, &Choice> =
        choices.items.iter().map(|c| (c.id.as_str(), c)).collect();
    let rows = entries
        .iter()
        .enumerate()
        .map(|(idx, e)| {
            let choice = choice_map.get(e.story_id.as_str()).copied();
            let item = active_preview.items.get(idx);
            let title = choice
                .and_then(|c| c.title.clone())
                .unwrap_or_else(|| format!("Article {} (titre indisponible)", e.story_id));
            let meta_label = match item {
                Some(i) => format!("{} · {}", format_label(i.format), kind_label(i.kind)),
                None => match choice.and_then(|c| c.format.zip(c.kind)) {
                    Some((f, k)) => format!("{} · {}", format_label(f), kind_label(k)),
                    None => "Métadonnées inconnues".into(),
                },
            };
            let (status_label, can_refresh, current_version) = match choice {
                Some(c) if c.state == PublicState::Published => {
                    let matches_current = c.revision_id.as_deref() == Some(e.revision_id.as_str())
                        && c.lock_version == e.expected_story_version;
                    if matches_current {
                        (
                            format!("Publié · v{}", c.lock_version),
                            false,
                            c.lock_version,
                        )
                    } else {
                        (
                            format!(
                                "Version modifiée (préparée v{}, actuelle v{})",
                                e.expected_story_version, c.lock_version
                            ),
                            c.revision_id.is_some(),
                            c.lock_version,
                        )
                    }
                }
                Some(c) => (
                    format!(
                        "{} · v{} (non sélectionnable)",
                        state_label(c.state),
                        c.lock_version
                    ),
                    false,
                    c.lock_version,
                ),
                None => ("État actuel indisponible".into(), false, 0),
            };
            SelectionRow {
                story_id: e.story_id.clone(),
                revision_id: e.revision_id.clone(),
                section: e.section.clone(),
                expected_story_version: e.expected_story_version,
                is_lead: lead.as_deref() == Some(e.story_id.as_str()),
                title,
                words: item.map(|i| i.words),
                meta_label,
                status_label,
                can_refresh,
                current_version,
            }
        })
        .collect();

    let choice_rows = choices
        .items
        .iter()
        .filter(|c| c.state == PublicState::Published)
        .map(|c| ChoiceRow {
            id: c.id.clone(),
            title: c
                .title
                .clone()
                .unwrap_or_else(|| format!("Article {}", c.id)),
            section_label: c
                .section
                .as_deref()
                .map(|s| section_label(state, s).to_owned())
                .unwrap_or_else(|| "Non classé".into()),
            format_label: c.format.map(format_label).unwrap_or("Inconnu"),
            language: c.language.clone().unwrap_or_else(|| "?".into()),
            lock_version: c.lock_version,
            state_label: state_label(c.state),
            can_add: c.revision_id.is_some(),
        })
        .collect();

    let actions = drafts.history(session, id, history_before).await?;
    let history_next = (actions.len() == 20)
        .then(|| {
            actions
                .last()
                .map(|a| with_query(&edition_route(id), &[("history_before", &a.id.to_string())]))
        })
        .flatten();
    let history = actions
        .into_iter()
        .map(|a| HistoryRow {
            created_at: stamp(state, a.created_at),
            action: action_label(&a.action),
            lock_version: a.lock_version,
            actor_id: a.actor_id,
            reason: a.reason,
        })
        .collect();

    let mut v = base_view(
        state,
        session,
        format!("Édition du {}", stored.head.edition_date),
    );
    v.message = message;
    v.detail = Some(DetailView {
        public_href: (stored.head.state == "published")
            .then(|| format!("/edition/{}", stored.head.edition_date)),
        edition_date: stored.head.edition_date.to_string(),
        publication_timezone: stored.head.publication_timezone,
        state_label: edition_state_label(&stored.head.state),
        is_draft: stored.head.state == "draft",
        lock_version: stored.head.lock_version,
        form_version,
        action: edition_route(id),
        publish_action: format!("{}/publish", edition_route(id)),
        item_count: active_preview.items.len(),
        min_stories: state.config.editorial.edition.min_stories,
        max_stories: state.config.editorial.edition.max_stories,
        target_minutes: state.config.editorial.edition_target_minutes,
        total_words: active_preview.total_words,
        estimated_minutes: active_preview.estimated_minutes,
        approximate_articles: active_preview.approximate_articles,
        has_approximate: active_preview.approximate_articles > 0,
        warnings: active_preview
            .warnings
            .into_iter()
            .map(|w| w.message)
            .collect(),
        saved_warnings,
        sections: section_options(state),
        rows,
        reason,
        publish_reason: publish_own.map(|p| p.reason.clone()).unwrap_or_default(),
        confirm_warnings: publish_own.is_some_and(|p| p.confirm_warnings),
        choices: choice_rows,
        choices_after,
        choices_next: choices.next,
        history,
        history_next,
    });
    Ok(v)
}

async fn board(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Extension(query): Extension<QueryValues>,
) -> Response {
    let result = async {
        if query
            .0
            .keys()
            .any(|k| !matches!(k.as_str(), "filter" | "before_date" | "before_id"))
        {
            return Err(AppError::Validation("Paramètre de filtre inconnu."));
        }
        let filter_key = query
            .0
            .get("filter")
            .map(String::as_str)
            .unwrap_or("drafts");
        let cursor = match (query.0.get("before_date"), query.0.get("before_id")) {
            (None, None) => None,
            (Some(day), Some(id)) if valid_id(id) => Some(Cursor {
                date: date(day)?,
                id: id.clone(),
            }),
            _ => return Err(AppError::Validation("Curseur de pagination invalide.")),
        };
        board_view(
            &state,
            &session,
            filter_key,
            cursor.as_ref(),
            String::new(),
            String::new(),
            None,
        )
        .await
    }
    .await;
    match result {
        Ok(v) => respond(v, StatusCode::OK),
        Err(e) => fail(&state, e),
    }
}

async fn create(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    raw: Result<RawForm, RawFormRejection>,
) -> Response {
    let mut day_text = String::new();
    let mut reason = String::new();
    let result = async {
        let mut map = parse_raw_pairs(raw)?;
        day_text = map
            .remove("date")
            .ok_or(AppError::Validation("Date d’édition requise."))?;
        reason = map
            .remove("reason")
            .ok_or(AppError::Validation("Motif privé requis."))?;
        if !map.is_empty() {
            return Err(AppError::Validation("Champ inconnu."));
        }
        let parsed: NaiveDate = date(&day_text)?;
        let head = service(&state)?.create(&session, parsed, &reason).await?;
        Ok(edition_route(&head.id))
    }
    .await;
    let (status, message) = match result {
        Ok(url) => return Redirect::to(&url).into_response(),
        Err(AppError::Conflict) => (
            StatusCode::CONFLICT,
            "Une édition existe déjà pour cette date et ce fuseau. Votre saisie est conservée."
                .into(),
        ),
        Err(AppError::Validation(text)) => (
            StatusCode::BAD_REQUEST,
            format!("Brouillon non créé, saisie conservée. {text}"),
        ),
        Err(e) => return fail(&state, e),
    };
    let Some(auth) = &state.auth else {
        return fail(&state, AppError::Unavailable);
    };
    if let Err(e) = auth.reauthorise(&session, Permission::Edit).await {
        return super::failure(&state, e);
    }
    match board_view(
        &state,
        &session,
        "drafts",
        None,
        day_text,
        reason,
        Some(message),
    )
    .await
    {
        Ok(v) => respond(v, status),
        Err(e) => fail(&state, e),
    }
}

async fn show(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Extension(query): Extension<QueryValues>,
    Path(id): Path<String>,
) -> Response {
    let result = async {
        if query.0.keys().any(|k| k != "history_before") {
            return Err(AppError::Validation("Paramètre inconnu."));
        }
        let history_before = query
            .0
            .get("history_before")
            .map(|v| {
                v.parse::<i64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or(AppError::Validation("Curseur d’historique invalide."))
            })
            .transpose()?;
        detail_view(
            &state,
            &session,
            &id,
            history_before,
            None,
            None,
            None,
            None,
        )
        .await
    }
    .await;
    match result {
        Ok(v) => respond(v, StatusCode::OK),
        Err(e) => fail(&state, e),
    }
}

async fn compose(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(id): Path<String>,
    raw: Result<RawForm, RawFormRejection>,
) -> Response {
    let mut form = match parse_compose(raw) {
        Ok(f) => f,
        Err(e) => return fail(&state, e),
    };
    let mut own_preview = None;
    let result: Result<Option<String>, AppError> = async {
        let drafts = service(&state)?;
        match form.intent.as_str() {
            "save" => {
                drafts
                    .save(
                        &session,
                        &id,
                        form.version,
                        &form.rows,
                        form.lead.as_deref(),
                        &form.reason,
                    )
                    .await?;
                Ok(Some(edition_route(&id)))
            }
            "preview" => {
                own_preview = Some(
                    drafts
                        .prepare(&session, &form.rows, form.lead.as_deref())
                        .await?,
                );
                Ok(None)
            }
            v if v.starts_with("add:") => {
                let story_id = &v[4..];
                if !valid_id(story_id) {
                    return Err(AppError::Validation("Identifiant d’article invalide."));
                }
                if form.rows.len() >= MAX_STORIES {
                    return Err(AppError::Validation(
                        "La limite de 100 articles par édition est atteinte.",
                    ));
                }
                let keep = vec![story_id.to_owned()];
                let choices = drafts.story_choices(&session, None, &keep).await?;
                let choice = choices
                    .items
                    .into_iter()
                    .find(|c| c.id == story_id && c.state == PublicState::Published)
                    .ok_or(AppError::Conflict)?;
                let revision_id = choice.revision_id.ok_or(AppError::Conflict)?;
                let section = choice
                    .section
                    .unwrap_or_else(|| state.config.taxonomy.fallback.id.clone());
                form.rows.push(EntryInput {
                    story_id: choice.id,
                    revision_id,
                    section,
                    expected_story_version: choice.lock_version,
                });
                own_preview = Some(
                    drafts
                        .prepare(&session, &form.rows, form.lead.as_deref())
                        .await?,
                );
                Ok(None)
            }
            v if v.starts_with("remove:") => {
                let idx = v[7..]
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i < form.rows.len())
                    .ok_or(AppError::Validation("Ligne à retirer introuvable."))?;
                let removed = form.rows.remove(idx);
                if form.lead.as_deref() == Some(removed.story_id.as_str())
                    && !form.rows.iter().any(|r| r.story_id == removed.story_id)
                {
                    form.lead = None;
                }
                own_preview = Some(
                    drafts
                        .prepare(&session, &form.rows, form.lead.as_deref())
                        .await?,
                );
                Ok(None)
            }
            v if v.starts_with("up:") => {
                let idx = v[3..]
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i > 0 && *i < form.rows.len())
                    .ok_or(AppError::Validation("Déplacement impossible."))?;
                form.rows.swap(idx - 1, idx);
                own_preview = Some(
                    drafts
                        .prepare(&session, &form.rows, form.lead.as_deref())
                        .await?,
                );
                Ok(None)
            }
            v if v.starts_with("down:") => {
                let idx = v[5..]
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i + 1 < form.rows.len())
                    .ok_or(AppError::Validation("Déplacement impossible."))?;
                form.rows.swap(idx, idx + 1);
                own_preview = Some(
                    drafts
                        .prepare(&session, &form.rows, form.lead.as_deref())
                        .await?,
                );
                Ok(None)
            }
            v if v.starts_with("refresh:") => {
                let idx = v[8..]
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i < form.rows.len())
                    .ok_or(AppError::Validation("Ligne à actualiser introuvable."))?;
                let story_id = form.rows[idx].story_id.clone();
                let choices = drafts
                    .story_choices(&session, None, std::slice::from_ref(&story_id))
                    .await?;
                let choice = choices
                    .items
                    .into_iter()
                    .find(|c| c.id == story_id && c.state == PublicState::Published)
                    .ok_or(AppError::Conflict)?;
                form.rows[idx].revision_id = choice.revision_id.ok_or(AppError::Conflict)?;
                form.rows[idx].expected_story_version = choice.lock_version;
                own_preview = Some(
                    drafts
                        .prepare(&session, &form.rows, form.lead.as_deref())
                        .await?,
                );
                Ok(None)
            }
            v if v.starts_with("choices_page:") => {
                let next = &v[13..];
                if !next.is_empty() && !valid_id(next) {
                    return Err(AppError::Validation("Curseur de choix invalide."));
                }
                form.choices_after = next.to_owned();
                own_preview = Some(
                    drafts
                        .prepare(&session, &form.rows, form.lead.as_deref())
                        .await?,
                );
                Ok(None)
            }
            _ => Err(AppError::Validation("Action d’édition inconnue.")),
        }
    }
    .await;
    let (status, message) = match result {
        Ok(Some(url)) => return Redirect::to(&url).into_response(),
        Ok(None) => (
            StatusCode::OK,
            "Prévisualisation non enregistrée : votre sélection et vos versions préparées sont conservées ci-dessous.".into(),
        ),
        Err(AppError::Conflict) => (
            StatusCode::CONFLICT,
            "L’édition ou un article sélectionné a changé (ou n’est plus publié). Votre saisie est conservée ; vérifiez chaque version avant d’enregistrer.".into(),
        ),
        Err(AppError::Validation(text)) => (
            StatusCode::BAD_REQUEST,
            format!("Brouillon non enregistré, saisie conservée. {text}"),
        ),
        Err(e) => return fail(&state, e),
    };
    let Some(auth) = &state.auth else {
        return fail(&state, AppError::Unavailable);
    };
    if let Err(e) = auth.reauthorise(&session, Permission::Edit).await {
        return super::failure(&state, e);
    }
    match detail_view(
        &state,
        &session,
        &id,
        None,
        Some(&form),
        own_preview,
        None,
        Some(message),
    )
    .await
    {
        Ok(v) => respond(v, status),
        Err(e) => fail(&state, e),
    }
}

async fn publish(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(id): Path<String>,
    raw: Result<RawForm, RawFormRejection>,
) -> Response {
    let mut input = PublishForm::default();
    let result = async {
        let mut map = parse_raw_pairs(raw)?;
        input.version = map
            .remove("version")
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| *v >= 0)
            .ok_or(AppError::Validation("Version d’édition invalide."))?;
        input.reason = map
            .remove("reason")
            .ok_or(AppError::Validation("Motif de publication requis."))?;
        input.confirm_warnings = match map.remove("confirm_warnings").as_deref() {
            None => false,
            Some("yes") => true,
            Some(_) => {
                return Err(AppError::Validation(
                    "Confirmation d’avertissement invalide.",
                ));
            }
        };
        if !map.is_empty() {
            return Err(AppError::Validation("Champ de publication inconnu."));
        }
        service(&state)?
            .publish(
                &session,
                &id,
                input.version,
                &input.reason,
                input.confirm_warnings,
            )
            .await?;
        Ok(edition_route(&id))
    }
    .await;
    let (status, message) = match result {
        Ok(url) => return Redirect::to(&url).into_response(),
        Err(AppError::Conflict) => (
            StatusCode::CONFLICT,
            "L’édition ou un de ses articles a changé (ou a été retiré). Actualisez la sélection avant de publier ; votre motif est conservé.".into(),
        ),
        Err(AppError::Validation(text)) => (
            StatusCode::BAD_REQUEST,
            format!("Édition non publiée, saisie conservée. {text}"),
        ),
        Err(e) => return fail(&state, e),
    };
    let Some(auth) = &state.auth else {
        return fail(&state, AppError::Unavailable);
    };
    if let Err(e) = auth.reauthorise(&session, Permission::Publish).await {
        return super::failure(&state, e);
    }
    match detail_view(
        &state,
        &session,
        &id,
        None,
        None,
        None,
        Some(&input),
        Some(message),
    )
    .await
    {
        Ok(v) => respond(v, status),
        Err(e) => fail(&state, e),
    }
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/editions", get(board).post(create))
        .route("/admin/editions/{id}", get(show).post(compose))
        .route("/admin/editions/{id}/publish", post(publish))
}
