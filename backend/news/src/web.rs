use crate::{
    auth::AuthService,
    config::Config,
    content::{
        ArticleKind, ContentBlock, EditionCursor, PageSize, Revision, SectionBlock, valid_id,
    },
    error::AppError,
    persistence,
    repository::Repository,
};
use askama::Template;
use axum::{
    Extension, Json, Router,
    body::{Body, to_bytes},
    extract::{MatchedPath, Path, Request, State, rejection::PathRejection},
    http::{HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use chrono::NaiveDate;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_BODY: usize = 64 * 1024;
const MAX_EDITOR_BODY: usize = 4 * 1024 * 1024;
fn body_limit(method: &Method, path: &str, admin_enabled: bool) -> usize {
    if !admin_enabled || *method != Method::POST {
        return MAX_BODY;
    }
    if path == "/admin/editor" {
        return MAX_EDITOR_BODY;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if matches!(
        parts.as_slice(),
        ["", "admin", "editor", "story", id] | ["", "admin", "editor", "story", id, "sources"]
            if !id.is_empty()
    ) {
        MAX_EDITOR_BODY
    } else {
        MAX_BODY
    }
}
#[derive(Clone)]
struct MatchedRoute(String);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
static REQUEST_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct AppState {
    config: Arc<Config>,
    pool: PgPool,
    request_timeout: Duration,
    auth: Option<Arc<AuthService>>,
    editor_pool: Option<PgPool>,
    metrics: Arc<crate::telemetry::Metrics>,
}
#[derive(Clone)]
struct QueryValues(BTreeMap<String, String>);

const READER_CSS: &str = include_str!("../static/reader.css");
const READER_JS: &str = include_str!("../static/reader.js");

#[derive(Template)]
#[template(path = "page.html")]
struct Page {
    masthead: String,
    title: String,
    theme: crate::theme::Theme,
    print_size: Option<&'static str>,
    active_nav: &'static str,
    canonical: Option<String>,
    meta_description: Option<String>,
    json_ld: Option<String>,
    withdrawn_story_id: Option<String>,
    message: Option<String>,
    edition_stale: bool,
    edition_cards: Vec<EditionCard>,
    prev_edition_href: Option<String>,
    next_edition_href: Option<String>,
    items: Vec<Item>,
    next: Option<String>,
    article: Option<Revision>,
    article_date: String,
    evidence: Option<crate::citations::Report>,
    length: Option<crate::length::Report>,
    length_private: bool,
    legacy: bool,
    notices: Vec<NoticeItem>,
    notices_next: Option<String>,
    language_notice: Option<String>,
    language_options: Vec<LanguageLink>,
    translated_disagreements: Vec<crate::translations::DisplayDisagreement>,
}
struct EditionCard {
    is_lead: bool,
    section_label: String,
    title: String,
    href: Option<String>,
    language: Option<String>,
    detail: String,
    reading_label: String,
    sources_label: String,
    lang_label: String,
    excerpt: Option<String>,
    status_note: Option<String>,
    secondary_label: Option<String>,
    secondary_href: Option<String>,
    withdrawn: bool,
}
struct LanguageLink {
    code: String,
    label: String,
    href: String,
    active: bool,
    status: &'static str,
}
struct NoticeItem {
    label: &'static str,
    reason: String,
    instant: String,
    date: String,
}
struct Item {
    title: String,
    href: Option<String>,
    detail: String,
    secondary_label: Option<String>,
    secondary_href: Option<String>,
}
impl Page {
    fn new(config: &Config, title: impl Into<String>, path: Option<&str>) -> Self {
        Self {
            masthead: config.masthead.clone(),
            title: title.into(),
            theme: config.theme,
            print_size: None,
            active_nav: "",
            canonical: path.map(|path| {
                // Only paths constructed by this module enter here; never trust Host/Forwarded.
                format!(
                    "{}{}",
                    config.public_url.as_str().trim_end_matches('/'),
                    path
                )
            }),
            meta_description: None,
            json_ld: None,
            withdrawn_story_id: None,
            message: None,
            edition_stale: false,
            edition_cards: vec![],
            prev_edition_href: None,
            next_edition_href: None,
            items: vec![],
            next: None,
            article: None,
            article_date: String::new(),
            evidence: None,
            length: None,
            length_private: false,
            legacy: false,
            notices: vec![],
            notices_next: None,
            language_notice: None,
            language_options: vec![],
            translated_disagreements: vec![],
        }
    }
    fn with_theme_query(mut self, query: &QueryValues) -> Self {
        self.theme = self.theme.with_query(
            query.0.get("paper").map(String::as_str),
            query.0.get("density").map(String::as_str),
            query.0.get("font").map(String::as_str),
        );
        self.print_size =
            query
                .0
                .get("print")
                .and_then(|v| match v.trim().to_ascii_lowercase().as_str() {
                    "a4" => Some("a4"),
                    "letter" => Some("letter"),
                    _ => None,
                });
        self
    }
}

pub fn router(config: Arc<Config>, pool: PgPool) -> Router {
    let editor_pool = persistence::editor_pool(&config);
    router_with_editor(config, pool, editor_pool)
}
pub fn router_with_editor(
    config: Arc<Config>,
    pool: PgPool,
    editor_pool: Option<PgPool>,
) -> Router {
    let private_pool = if config.admin_enabled() {
        editor_pool.clone()
    } else {
        None
    };
    let auth = if config.admin_enabled() {
        editor_pool.map(|pool| Arc::new(AuthService::new(pool, &config.public_url)))
    } else {
        None
    };
    let state = AppState {
        config,
        pool,
        request_timeout: REQUEST_TIMEOUT,
        auth,
        editor_pool: private_pool,
        metrics: Arc::new(crate::telemetry::Metrics::new()),
    };
    let admin_routes = admin::routes(state.clone());
    with_boundary(
        Router::new()
            .route("/", get(home))
            .route("/assets/reader.css", get(reader_css))
            .route("/assets/reader.js", get(reader_js))
            .route("/feed.xml", get(rss_feed))
            .route("/atom.xml", get(atom_feed))
            .route("/sitemap.xml", get(sitemap_index))
            .route("/sitemap/editions/{page}", get(sitemap_editions))
            .route("/sitemap/stories/{page}", get(sitemap_stories))
            .route("/robots.txt", get(robots_txt))
            .route("/edition/{date}", get(edition))
            .route("/story/{id}", get(story))
            .route("/archive", get(reader_views::archive))
            .route("/recherche", get(reader_views::search))
            .route("/sujets", get(reader_views::topics))
            .route("/sujets/{id}", get(reader_views::thread_detail))
            .route("/thread/{id}", get(reader_views::thread_detail))
            .merge(admin_routes)
            .route("/health/live", get(live))
            .route("/health/ready", get(ready))
            .fallback(not_found)
            .method_not_allowed_fallback(method_not_allowed),
        state,
    )
}
fn with_boundary(routes: Router<AppState>, state: AppState) -> Router {
    routes
        .route_layer(middleware::from_fn(tag_matched_route))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            request_boundary,
        ))
        .with_state(state)
}
async fn tag_matched_route(request: Request, next: Next) -> Response {
    let matched = request
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned());
    let mut response = next.run(request).await;
    if let Some(path) = matched {
        response.extensions_mut().insert(MatchedRoute(path));
    }
    response
}

fn render(config: &Config, result: Result<Page, AppError>) -> Response {
    match result {
        Ok(page) => render_status(StatusCode::OK, page),
        Err(error) => match error {
            AppError::Validation(_) => message(
                config,
                StatusCode::BAD_REQUEST,
                "Requête invalide",
                "Vérifiez l’adresse et les paramètres de la requête.",
            ),
            AppError::NotFound => message(
                config,
                StatusCode::NOT_FOUND,
                "Page introuvable",
                "Cette ressource publiée est introuvable.",
            ),
            // A reader cannot fix a misconfigured DB role or malformed stored data.
            _ => message(
                config,
                StatusCode::SERVICE_UNAVAILABLE,
                "Service indisponible",
                "Les données sont temporairement indisponibles. Réessayez plus tard.",
            ),
        },
    }
}
fn render_status(status: StatusCode, page: Page) -> Response {
    match page.render() {
        Ok(html) => (status, Html(html)).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Page indisponible.").into_response(),
    }
}
fn message(config: &Config, status: StatusCode, title: &str, text: &str) -> Response {
    let mut page = Page::new(config, title, None);
    page.message = Some(text.into());
    render_status(status, page)
}
async fn reader(state: &AppState) -> Result<Repository, AppError> {
    if !persistence::schema_available(&state.pool).await {
        return Err(AppError::Unavailable);
    }
    Ok(Repository::new(state.pool.clone()))
}

fn date(value: &str) -> Result<NaiveDate, AppError> {
    let parsed = NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| AppError::Validation("Invalid edition date."))?;
    if value.len() != 10 || value < "0001-01-01" || parsed.format("%Y-%m-%d").to_string() != value {
        return Err(AppError::Validation("Invalid edition date."));
    }
    Ok(parsed)
}
fn path_segment(prefix: &str, id: &str) -> String {
    let mut url = url::Url::parse("https://route.invalid").expect("static origin");
    url.path_segments_mut()
        .expect("static base")
        .extend([prefix, id]);
    url.path().to_owned()
}
fn with_query(path: &str, pairs: &[(&str, &str)]) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter().copied())
        .finish();
    format!("{path}?{query}")
}

async fn reader_css() -> Response {
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/css; charset=utf-8"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
        ],
        READER_CSS,
    )
        .into_response()
}

async fn reader_js() -> Response {
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/javascript; charset=utf-8"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            ),
        ],
        READER_JS,
    )
        .into_response()
}

async fn rss_feed(State(state): State<AppState>) -> Response {
    let result: Result<String, AppError> = async {
        let _ = reader(&state).await?;
        let stories = crate::syndication::recent_published_stories(
            &state.pool,
            &state.config.editorial.publication_timezone,
        )
        .await?;
        Ok(crate::syndication::render_rss(
            &state.config.masthead,
            &state.config.public_url,
            &stories,
            state.config.feed_content_mode,
        ))
    }
    .await;
    match result {
        Ok(xml) => (
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/rss+xml; charset=utf-8"),
            )],
            xml,
        )
            .into_response(),
        Err(err) => render(&state.config, Err(err)),
    }
}

async fn atom_feed(State(state): State<AppState>) -> Response {
    let result: Result<String, AppError> = async {
        let _ = reader(&state).await?;
        let stories = crate::syndication::recent_published_stories(
            &state.pool,
            &state.config.editorial.publication_timezone,
        )
        .await?;
        Ok(crate::syndication::render_atom(
            &state.config.masthead,
            &state.config.public_url,
            &stories,
            state.config.feed_content_mode,
        ))
    }
    .await;
    match result {
        Ok(xml) => (
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/atom+xml; charset=utf-8"),
            )],
            xml,
        )
            .into_response(),
        Err(err) => render(&state.config, Err(err)),
    }
}

async fn sitemap_index(State(state): State<AppState>) -> Response {
    let result: Result<String, AppError> = async {
        let _ = reader(&state).await?;
        crate::syndication::render_sitemap_index(
            &state.pool,
            &state.config.public_url,
            &state.config.editorial.publication_timezone,
        )
        .await
    }
    .await;
    match result {
        Ok(xml) => (
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/xml; charset=utf-8"),
            )],
            xml,
        )
            .into_response(),
        Err(err) => render(&state.config, Err(err)),
    }
}

fn parse_sitemap_page(raw: &str) -> Result<i64, AppError> {
    let stem = raw.strip_suffix(".xml").ok_or(AppError::NotFound)?;
    let num = stem.parse::<i64>().map_err(|_| AppError::NotFound)?;
    if (1..=200).contains(&num) {
        Ok(num)
    } else {
        Err(AppError::NotFound)
    }
}

async fn sitemap_editions(
    State(state): State<AppState>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let result: Result<String, AppError> = async {
        let Path(raw) = path.map_err(|_| AppError::NotFound)?;
        let page = parse_sitemap_page(&raw)?;
        let _ = reader(&state).await?;
        crate::syndication::render_editions_sitemap(
            &state.pool,
            &state.config.public_url,
            &state.config.editorial.publication_timezone,
            page,
        )
        .await
    }
    .await;
    match result {
        Ok(xml) => (
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/xml; charset=utf-8"),
            )],
            xml,
        )
            .into_response(),
        Err(err) => render(&state.config, Err(err)),
    }
}

async fn sitemap_stories(
    State(state): State<AppState>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let result: Result<String, AppError> = async {
        let Path(raw) = path.map_err(|_| AppError::NotFound)?;
        let page = parse_sitemap_page(&raw)?;
        let _ = reader(&state).await?;
        crate::syndication::render_stories_sitemap(&state.pool, &state.config.public_url, page)
            .await
    }
    .await;
    match result {
        Ok(xml) => (
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/xml; charset=utf-8"),
            )],
            xml,
        )
            .into_response(),
        Err(err) => render(&state.config, Err(err)),
    }
}

async fn robots_txt(State(state): State<AppState>) -> Response {
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        )],
        crate::syndication::render_robots_txt(&state.config.public_url),
    )
        .into_response()
}

async fn home(State(state): State<AppState>, Extension(query): Extension<QueryValues>) -> Response {
    let result = async {
        let repository = reader(&state).await?;
        match repository
            .latest_edition(&state.config.editorial.publication_timezone)
            .await?
        {
            Some(edition) => {
                edition_page(&state, &repository, edition.edition_date, "/", true, &query).await
            }
            None => {
                let mut page = Page::new(&state.config, "Aucune édition publiée", Some("/"))
                    .with_theme_query(&query);
                page.active_nav = "home";
                page.message = Some("Le journal ne contient encore aucune édition publiée.".into());
                Ok(page)
            }
        }
    }
    .await;
    render(&state.config, result)
}
async fn edition(
    State(state): State<AppState>,
    Extension(query): Extension<QueryValues>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let result = async {
        let Path(value) = path.map_err(|_| AppError::Validation("Invalid path."))?;
        let day = date(&value)?;
        let repository = reader(&state).await?;
        edition_page(
            &state,
            &repository,
            day,
            &format!("/edition/{day}"),
            false,
            &query,
        )
        .await
    }
    .await;
    render(&state.config, result)
}
fn format_label(format: crate::content::ArticleFormat) -> &'static str {
    match format {
        crate::content::ArticleFormat::Brief => "Brève",
        crate::content::ArticleFormat::Standard => "Article",
        crate::content::ArticleFormat::Analysis => "Analyse",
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
fn taxonomy_section_label<'a>(config: &'a Config, id: &'a str) -> &'a str {
    if config.taxonomy.fallback.id == id {
        return &config.taxonomy.fallback.label;
    }
    config
        .taxonomy
        .sections
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.label.as_str())
        .unwrap_or(id)
}
async fn edition_page(
    state: &AppState,
    repository: &Repository,
    day: NaiveDate,
    canonical_path: &str,
    is_home: bool,
    query: &QueryValues,
) -> Result<Page, AppError> {
    let snapshot = repository
        .edition_snapshot(day, &state.config.editorial.publication_timezone)
        .await?;
    let mut page = Page::new(
        &state.config,
        format!("Édition du {}", snapshot.edition.edition_date),
        Some(canonical_path),
    )
    .with_theme_query(query);
    page.active_nav = if is_home { "home" } else { "archive" };
    page.prev_edition_href = snapshot.previous_edition.map(|d| format!("/edition/{d}"));
    page.next_edition_href = snapshot.next_edition.map(|d| format!("/edition/{d}"));
    let mut total_words: u64 = 0;
    let mut approx_count: usize = 0;
    let mut readable_count: usize = 0;
    let wpm = u64::from(state.config.editorial.reading_words_per_minute);
    for entry in snapshot.entries {
        let section = taxonomy_section_label(&state.config, &entry.section).to_owned();
        let card = match entry.revision {
            Some(revision) => {
                readable_count += 1;
                let words = crate::length::body_words(&revision.body);
                total_words += u64::from(words);
                let reading_label = if crate::length::supported(&revision.language) {
                    let mins = u64::from(words).div_ceil(wpm);
                    format!("~{mins} min ({words} mots)")
                } else {
                    approx_count += 1;
                    format!("{words} unités (estim. non calibrée)")
                };
                let sources_label = if entry.source_count > 0 {
                    format!(
                        "{} source(s) · {} origine(s)",
                        entry.source_count, entry.origin_count
                    )
                } else {
                    String::new()
                };
                let mut langs = vec![revision.language.to_ascii_uppercase()];
                for tr in &entry.available_translations {
                    let up = tr.to_ascii_uppercase();
                    if !langs.contains(&up) {
                        langs.push(up);
                    }
                }
                let lang_label = format!("Langues : {}", langs.join(", "));
                let detail = format!(
                    "{} · {}",
                    format_label(revision.format),
                    kind_label(revision.kind)
                );
                let excerpt = revision
                    .visible_standfirst()
                    .or_else(|| revision.visible_summary())
                    .map(str::to_owned);
                let status_note = entry
                    .corrected
                    .then(|| "Corrigé depuis cette édition".to_owned());
                let (secondary_label, secondary_href) = if entry.corrected {
                    (
                        Some("Lire la version actuelle".into()),
                        Some(path_segment("story", &entry.story_id)),
                    )
                } else {
                    (None, None)
                };
                EditionCard {
                    is_lead: entry.is_lead,
                    section_label: section,
                    title: revision.title,
                    href: Some(with_query(
                        &path_segment("story", &entry.story_id),
                        &[("revision", &entry.revision_id)],
                    )),
                    language: Some(revision.language),
                    detail,
                    reading_label,
                    sources_label,
                    lang_label,
                    excerpt,
                    status_note,
                    secondary_label,
                    secondary_href,
                    withdrawn: false,
                }
            }
            None => {
                let status_note = match entry.withdrawal_reason {
                    Some(reason) => format!("Avis de retrait : {reason}"),
                    None => "Avis de retrait : contenu indisponible.".to_owned(),
                };
                EditionCard {
                    is_lead: entry.is_lead,
                    section_label: section.clone(),
                    title: "Article retiré".into(),
                    href: None,
                    language: None,
                    detail: String::new(),
                    reading_label: String::new(),
                    sources_label: String::new(),
                    lang_label: String::new(),
                    excerpt: None,
                    status_note: Some(status_note),
                    secondary_label: Some("Voir l’avis de retrait".into()),
                    secondary_href: Some(path_segment("story", &entry.story_id)),
                    withdrawn: true,
                }
            }
        };
        page.edition_cards.push(card);
    }
    let mut notes = Vec::new();
    if is_home {
        let zone = state
            .config
            .editorial
            .publication_timezone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| AppError::InvalidData)?;
        let today = chrono::Utc::now().with_timezone(&zone).date_naive();
        if snapshot.edition.edition_date < today {
            page.edition_stale = true;
            notes.push(format!(
                "Dernière édition publiée : {} ({}). Aucune nouvelle édition n’est encore publiée aujourd’hui.",
                snapshot.edition.edition_date, snapshot.edition.publication_timezone
            ));
        }
    }
    if readable_count > 0 {
        if approx_count == 0 {
            let minutes =
                total_words.div_ceil(u64::from(state.config.editorial.reading_words_per_minute));
            notes.push(format!(
                "Temps de lecture estimé : {minutes} min ({total_words} mots)."
            ));
        } else {
            notes.push(format!(
                "{total_words} mots comptés ({approx_count} article(s) à décompte approximatif ; aucune estimation numérique globale)."
            ));
        }
    }
    if page.edition_cards.is_empty() {
        notes.push("Cette édition ne contient aucun article.".into());
    }
    if !notes.is_empty() {
        page.message = Some(notes.join(" "));
    }
    Ok(page)
}
async fn story(
    State(state): State<AppState>,
    Extension(query): Extension<QueryValues>,
    path: Result<Path<String>, PathRejection>,
) -> Response {
    let result = async {
        let Path(id) = path.map_err(|_| AppError::Validation("Invalid path."))?;
        if !valid_id(&id) {
            return Err(AppError::Validation("Invalid story ID."));
        }
        let revision_id = query.0.get("revision");
        if revision_id.is_some_and(|id| !valid_id(id)) {
            return Err(AppError::Validation("Invalid revision ID."));
        }
        let requested_lang = query.0.get("lang").map(String::as_str);
        let repository = reader(&state).await?;
        let before = query
            .0
            .get("notices_before")
            .map(|s| {
                s.parse::<i64>()
                    .ok()
                    .filter(|v| *v > 0)
                    .ok_or(AppError::Validation("Invalid notice cursor."))
            })
            .transpose()?;
        let base = path_segment("story", &id);
        let zone = state
            .config
            .editorial
            .publication_timezone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| AppError::InvalidData)?;
        let snapshot = repository
            .story_snapshot(
                &id,
                revision_id.map(String::as_str),
                before,
                requested_lang,
                &state.config.editorial,
            )
            .await?;
        let format_notices = |notices: crate::content::NoticePage| {
            let items = notices
                .items
                .into_iter()
                .map(|r| NoticeItem {
                    label: match r.action.as_str() {
                        "published" => "Publication",
                        "corrected" => "Correction",
                        _ => "Retrait",
                    },
                    reason: r.public_reason,
                    instant: r.created_at.to_rfc3339(),
                    date: r
                        .created_at
                        .with_timezone(&zone)
                        .format("%Y-%m-%d %H:%M %Z")
                        .to_string(),
                })
                .collect();
            let next = notices.next.map(|cursor| {
                let mut pairs = vec![("notices_before", cursor.to_string())];
                if let Some(revision) = revision_id {
                    pairs.push(("revision", revision.clone()));
                }
                with_query(
                    &base,
                    &pairs
                        .iter()
                        .map(|(k, v)| (*k, v.as_str()))
                        .collect::<Vec<_>>(),
                )
            });
            (items, next)
        };
        match snapshot {
            crate::repository::PublicStorySnapshot::Withdrawn { notices } => {
                let mut page = Page::new(&state.config, "Article retiré", Some(&base))
                    .with_theme_query(&query);
                page.withdrawn_story_id = Some(id.clone());
                let (items, next) = format_notices(notices);
                page.notices = items;
                page.notices_next = next;
                page.message = Some("Cet article a été retiré. Son contenu n’est plus proposé ; les motifs publics et avis conservés figurent ci-dessous.".into());
                Ok((StatusCode::GONE, page))
            }
            crate::repository::PublicStorySnapshot::Published {
                mut revision,
                current_revision_id,
                notices,
                evidence,
                length,
                variant,
            } => {
                let mut canonical_pairs = Vec::new();
                if let Some(rev) = revision_id {
                    canonical_pairs.push(("revision", rev.as_str()));
                }
                if requested_lang.is_some()
                    && variant.active_language != state.config.editorial.default_language
                {
                    canonical_pairs.push(("lang", variant.active_language.as_str()));
                }
                let canonical_path = if canonical_pairs.is_empty() {
                    base.clone()
                } else {
                    with_query(&base, &canonical_pairs)
                };
                // Apply single-revision resolved variant cleanly (never mixes revisions).
                revision.title = variant.title.clone();
                revision.standfirst = variant.standfirst.clone();
                revision.summary = variant.summary.clone();
                revision.body = variant.body.clone();
                revision.language = variant.active_language.clone();

                let mut page = Page::new(
                    &state.config,
                    revision.title.clone(),
                    Some(&canonical_path),
                )
                .with_theme_query(&query);
                page.article_date = revision
                    .created_at
                    .with_timezone(&zone)
                    .format("%Y-%m-%d %H:%M %Z")
                    .to_string();
                let description = crate::search::build_plain_snippet(
                    revision.standfirst.as_deref(),
                    revision.summary.as_deref(),
                    &revision.body,
                    None,
                );
                if !description.is_empty() {
                    page.meta_description = Some(description.clone());
                }
                if let Some(canon) = &page.canonical {
                    page.json_ld = Some(crate::syndication::article_json_ld(
                        &state.config.masthead,
                        canon,
                        &revision,
                        &description,
                    ));
                }
                let (items, next) = format_notices(notices);
                page.notices = items;
                page.notices_next = next;
                page.language_notice = match &variant.notice {
                    crate::translations::ResolutionNotice::None => None,
                    crate::translations::ResolutionNotice::ShowingTranslation {
                        language,
                        method,
                        review_state,
                        partial,
                    } => Some(if *partial {
                        format!(
                            "Traduction partielle en {} ({}, {}). Les sections non traduites restent en langue originale ({}).",
                            crate::translations::language_label_fr(language),
                            method.label_fr(),
                            review_state.label_fr(),
                            crate::translations::language_label_fr(&variant.original_language),
                        )
                    } else {
                        format!(
                            "Version en {} ({}, {}). Langue originale : {}.",
                            crate::translations::language_label_fr(language),
                            method.label_fr(),
                            review_state.label_fr(),
                            crate::translations::language_label_fr(&variant.original_language),
                        )
                    }),
                    crate::translations::ResolutionNotice::UntranslatedFallback {
                        requested,
                        showing,
                    } => Some(format!(
                        "Aucune traduction disponible en {} pour cette révision ; affichage en langue originale ({}).",
                        crate::translations::language_label_fr(requested),
                        crate::translations::language_label_fr(showing),
                    )),
                    crate::translations::ResolutionNotice::StaleTranslationFallback {
                        requested,
                        showing,
                        ..
                    } => Some(format!(
                        "La traduction en {} correspond à une révision antérieure et n’est plus à jour ; affichage de la version originale actuelle ({}).",
                        crate::translations::language_label_fr(requested),
                        crate::translations::language_label_fr(showing),
                    )),
                    crate::translations::ResolutionNotice::UnsupportedLocaleFallback {
                        requested,
                        showing,
                    } => Some(format!(
                        "Code de langue non pris en charge (« {} ») ; affichage en langue originale ({}).",
                        requested,
                        crate::translations::language_label_fr(showing),
                    )),
                };
                page.language_options = variant
                    .options
                    .iter()
                    .map(|opt| LanguageLink {
                        code: opt.language.clone(),
                        label: opt.label.clone(),
                        href: opt.href.clone(),
                        active: opt.active,
                        status: match &opt.availability {
                            crate::translations::VariantAvailability::Original => "Original",
                            crate::translations::VariantAvailability::Current {
                                partial: true,
                                ..
                            } => "Traduction partielle",
                            crate::translations::VariantAvailability::Current {
                                review_state:
                                    crate::translations::TranslationReviewState::LegacyUnverified,
                                ..
                            } => "Archive non vérifiée",
                            crate::translations::VariantAvailability::Current { .. } => {
                                "Traduction relue"
                            }
                            crate::translations::VariantAvailability::Stale { .. } => {
                                "Obsolète (révision antérieure)"
                            }
                        },
                    })
                    .collect();
                if let Some(disagreements) = variant.translated_disagreements.clone() {
                    page.translated_disagreements = disagreements;
                }
                if revision_id.is_some() {
                    let superseded = current_revision_id.as_deref() != Some(revision.id.as_str());
                    page.message = Some(if superseded {
                        "Vous consultez la révision conservée dans une édition. Une version corrigée plus récente existe.".into()
                    } else {
                        "Vous consultez la révision conservée dans une édition. La version actuelle peut être différente.".into()
                    });
                    page.items.push(Item {
                        title: "Lire la version actuelle".into(),
                        href: Some(base),
                        detail: String::new(),
                        secondary_label: None,
                        secondary_href: None,
                    });
                }
                page.evidence = Some(*evidence);
                page.length = Some(*length);
                page.legacy = matches!(
                    revision.kind,
                    ArticleKind::LegacySummary | ArticleKind::LegacySynthesis
                );
                page.article = Some(*revision);
                Ok((StatusCode::OK, page))
            }
        }
    }
    .await;
    match result {
        Ok((status, page)) => render_status(status, page),
        Err(e) => render(&state.config, Err(e)),
    }
}
async fn not_found(State(state): State<AppState>) -> Response {
    render(&state.config, Err(AppError::NotFound))
}
async fn method_not_allowed(State(state): State<AppState>, request: Request) -> Response {
    let path = request.uri().path();
    let allow = admin_allow(path).unwrap_or("GET, HEAD");
    let mut response = message(
        &state.config,
        StatusCode::METHOD_NOT_ALLOWED,
        "Méthode non autorisée",
        "Cette adresse n’accepte pas la méthode utilisée.",
    );
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(allow));
    response
}
fn admin_allow(path: &str) -> Option<&'static str> {
    if path == "/admin/login"
        || path == "/admin/sources"
        || path == "/admin/feeds"
        || path == "/admin/articles"
        || path == "/admin/editor"
        || path == "/admin/editor/origins"
        || path == "/admin/editor/threads"
        || path == "/admin/editions"
    {
        return Some("GET, HEAD, POST");
    }
    if path == "/admin/logout" {
        return Some("POST");
    }
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["", "admin", "sources" | "feeds" | "editions", id]
        | [
            "",
            "admin",
            "editor",
            "story" | "origins" | "thread-actions",
            id,
        ]
        | [
            "",
            "admin",
            "editor",
            "story",
            id,
            "sources" | "translations",
        ]
        | ["", "admin", "editor", "source", id, "origins"]
            if !id.is_empty() =>
        {
            Some("GET, HEAD, POST")
        }
        ["", "admin", "sources", id, "confirm" | "disable"]
        | ["", "admin", "feeds", id, "pause" | "resume" | "disable"]
        | ["", "admin", "articles", id, "notes" | "draft" | "extract"]
        | ["", "admin", "jobs", id, "replay" | "cancel"]
        | ["", "admin", "extractions", id, "cancel"]
        | ["", "admin", "batches", id, "enqueue"]
        | ["", "admin", "drafts", id, "classification" | "length"]
        | ["", "admin", "editions", id, "publish"]
        | [
            "",
            "admin",
            "editor",
            "story",
            id,
            "submit" | "review" | "publish" | "withdraw",
        ]
        | [
            "",
            "admin",
            "editor",
            "threads",
            id,
            "edit" | "member" | "remove" | "split" | "merge-preview" | "merge",
        ] if !id.is_empty() => Some("POST"),
        [
            "",
            "admin",
            "editor",
            "story",
            id,
            "translations",
            tid,
            "approve",
        ] if !id.is_empty() && !tid.is_empty() => Some("POST"),
        _ => None,
    }
}
async fn live() -> Json<Value> {
    Json(json!({"status": "ok"}))
}
async fn ready(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    let db_ok = persistence::database_available(&state.pool).await;
    if !db_ok {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "status": "database_unavailable",
                "database": "error",
                "schema": "unknown"
            })),
        );
    }
    if persistence::schema_available(&state.pool).await {
        (
            StatusCode::OK,
            Json(json!({
                "status": "schema_ready",
                "database": "ok",
                "schema": "ok"
            })),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "status": "schema_unavailable",
                "database": "ok",
                "schema": "mismatch_or_pending"
            })),
        )
    }
}

fn valid_percent_encoding(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    for index in 0..bytes.len() {
        if bytes[index] == b'%'
            && (index + 2 >= bytes.len()
                || !bytes[index + 1].is_ascii_hexdigit()
                || !bytes[index + 2].is_ascii_hexdigit())
        {
            return false;
        }
    }
    true
}
fn parse_query(raw: Option<&str>) -> Result<QueryValues, AppError> {
    let raw = raw.unwrap_or("");
    if !valid_percent_encoding(raw) {
        return Err(AppError::Validation("Malformed query encoding."));
    }
    let mut values = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(raw.as_bytes()) {
        if key.len() > 64
            || value.len() > 2048
            || key.is_empty()
            || values.len() >= 32
            || key
                .chars()
                .chain(value.chars())
                .any(|c| c.is_control() || c == '\u{fffd}')
            || values
                .insert(key.into_owned(), value.into_owned())
                .is_some()
        {
            return Err(AppError::Validation("Invalid query parameters."));
        }
    }
    Ok(QueryValues(values))
}
fn canonical_path(path: &str) -> Option<&str> {
    let trimmed = path.trim_end_matches('/');
    if trimmed == path {
        return None;
    }
    if matches!(trimmed, "/archive" | "/recherche" | "/sujets") {
        return Some(trimmed);
    }
    let parts: Vec<_> = trimmed.split('/').collect();
    if parts.len() == 3
        && matches!(parts[1], "story" | "edition" | "sujets" | "thread")
        && !parts[2].is_empty()
    {
        Some(trimmed)
    } else {
        None
    }
}
async fn request_boundary(State(state): State<AppState>, request: Request, next: Next) -> Response {
    // Always generate a server-owned request ID; never trust or reflect a caller-supplied value.
    let request_id = format!(
        "{:x}-{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        REQUEST_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let _client_trace = crate::telemetry::sanitize_request_id(
        request
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok()),
    );
    let if_none_match = request
        .headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let is_admin = request.uri().path() == "/admin" || request.uri().path().starts_with("/admin/");
    let is_health = request.uri().path().starts_with("/health/");
    let start = Instant::now();
    let method = request.method().clone();
    state.metrics.inc_in_flight();
    let result = tokio::time::timeout(state.request_timeout, async {
        if request.uri().path().len() > 4096
            || request.uri().query().is_some_and(|q| q.len() > 4096)
        {
            return message(
                &state.config,
                StatusCode::URI_TOO_LONG,
                "Adresse trop longue",
                "L’adresse dépasse la limite autorisée.",
            );
        }
        if !valid_percent_encoding(request.uri().path()) {
            return render(
                &state.config,
                Err(AppError::Validation("Malformed path encoding.")),
            );
        }
        let query = match parse_query(request.uri().query()) {
            Ok(query) => query,
            Err(e) => return render(&state.config, Err(e)),
        };
        let limit = body_limit(request.method(), request.uri().path(), state.auth.is_some());
        let (mut parts, body) = request.into_parts();
        if parts
            .headers
            .get(header::CONTENT_LENGTH)
            .and_then(|h| h.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .is_some_and(|n| n > limit as u64)
        {
            return message(
                &state.config,
                StatusCode::PAYLOAD_TOO_LARGE,
                "Requête trop volumineuse",
                "La requête dépasse la limite autorisée.",
            );
        }
        // Real streamed-body cap, including unknown routes; DefaultBodyLimit alone
        // would only apply when a handler actually consumes a body extractor.
        let body = match to_bytes(body, limit).await {
            Ok(bytes) => Body::from(bytes),
            Err(error) => {
                use std::error::Error;
                let too_large = error
                    .source()
                    .is_some_and(|source| source.is::<http_body_util::LengthLimitError>());
                return message(
                    &state.config,
                    if too_large {
                        StatusCode::PAYLOAD_TOO_LARGE
                    } else {
                        StatusCode::BAD_REQUEST
                    },
                    "Corps de requête invalide",
                    "Le corps de la requête est invalide ou dépasse la limite autorisée.",
                );
            }
        };
        if matches!(parts.method, Method::GET | Method::HEAD)
            && let Some(path) = canonical_path(parts.uri.path())
        {
            let location = match parts.uri.query() {
                Some(query) => format!("{path}?{query}"),
                None => path.to_owned(),
            };
            return Redirect::permanent(&location).into_response();
        }
        parts.extensions.insert(query);
        next.run(Request::from_parts(parts, body)).await
    })
    .await;
    let mut response = result.unwrap_or_else(|_| {
        message(
            &state.config,
            StatusCode::SERVICE_UNAVAILABLE,
            "Délai dépassé",
            "La requête a dépassé le délai autorisé. Réessayez plus tard.",
        )
    });
    let route = response
        .extensions_mut()
        .remove::<MatchedRoute>()
        .map(|r| r.0)
        .unwrap_or_else(|| "unmatched".into());
    // Compute content-hashed weak ETag on public 200 GET/HEAD responses so any revision,
    // correction, withdrawal, translation, theme, or print change immediately invalidates cache.
    if !is_admin
        && !is_health
        && matches!(method, Method::GET | Method::HEAD)
        && response.status() == StatusCode::OK
    {
        let (mut parts, body) = response.into_parts();
        if let Ok(bytes) = to_bytes(body, 4 * 1024 * 1024).await {
            use sha2::{Digest, Sha256};
            let hash = Sha256::digest(&bytes);
            let mut hex = String::with_capacity(16);
            for byte in &hash[..8] {
                hex.push_str(&format!("{byte:02x}"));
            }
            let etag = format!("W/\"{hex}\"");
            if let Ok(val) = HeaderValue::from_str(&etag) {
                parts.headers.insert(header::ETAG, val);
            }
            if !parts.headers.contains_key(header::CACHE_CONTROL) {
                parts.headers.insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("public, max-age=0, must-revalidate"),
                );
            }
            let matched_etag = if_none_match.as_deref().is_some_and(|inm| {
                inm.split(',')
                    .map(str::trim)
                    .any(|tag| tag == etag || tag == "*")
            });
            if matched_etag {
                parts.status = StatusCode::NOT_MODIFIED;
                response = Response::from_parts(parts, Body::empty());
            } else if method == Method::HEAD {
                response = Response::from_parts(parts, Body::empty());
            } else {
                response = Response::from_parts(parts, Body::from(bytes));
            }
        } else {
            response = Response::from_parts(parts, Body::empty());
        }
    } else if method == Method::HEAD {
        *response.body_mut() = Body::empty();
    }
    let status = response.status();
    let elapsed_ms = start.elapsed().as_millis() as u64;
    state.metrics.dec_in_flight();
    state.metrics.observe(&route, status.as_u16(), elapsed_ms);
    let headers = response.headers_mut();
    headers.insert(
        "x-request-id",
        HeaderValue::from_str(&request_id).expect("generated ASCII ID"),
    );
    if !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    headers.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    // no-referrer makes Chromium send Origin:null on same-origin form POSTs.
    // Keep same-origin form provenance while withholding external referrers.
    headers.insert("referrer-policy", HeaderValue::from_static("same-origin"));
    headers.insert(
        "content-security-policy",
        HeaderValue::from_static(if is_admin {
            "default-src 'none'; style-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"
        } else {
            "default-src 'none'; style-src 'self'; script-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"
        }),
    );
    if status.is_client_error() || status.is_server_error() || is_admin {
        headers.insert("x-robots-tag", HeaderValue::from_static("noindex"));
    }
    if status == StatusCode::SERVICE_UNAVAILABLE {
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    }
    tracing::info!(
        request_id,
        route,
        method = match method {
            Method::GET => "GET",
            Method::HEAD => "HEAD",
            Method::POST => "POST",
            Method::PUT => "PUT",
            Method::PATCH => "PATCH",
            Method::DELETE => "DELETE",
            Method::OPTIONS => "OPTIONS",
            _ => "OTHER",
        },
        status = status.as_u16(),
        elapsed_ms,
        "http request completed"
    );
    response
}

mod admin;
mod reader_views;
#[cfg(test)]
mod tests;
