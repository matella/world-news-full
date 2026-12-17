use super::*;
use crate::{
    content::{ContentBlock, valid_claim_id, valid_id},
    translations::{
        TranslationDraftInput, TranslationMethod, TranslationReviewState, TranslationService,
    },
};

#[derive(Template)]
#[template(path = "translations.html")]
struct TranslationsPage {
    masthead: String,
    csrf: String,
    story_id: String,
    source_revision_id: String,
    source_language: String,
    is_publisher: bool,
    flash: Option<String>,
    error: Option<String>,
    draft_language: String,
    draft_title: String,
    draft_standfirst: String,
    draft_summary: String,
    draft_body: String,
    draft_note: String,
    items: Vec<TranslationItem>,
}

struct TranslationItem {
    id: String,
    source_revision_id: String,
    source_revision_number: i32,
    language: String,
    number: i32,
    title: String,
    method_label: &'static str,
    state_label: &'static str,
    is_stale: bool,
    can_approve: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateForm {
    csrf: String,
    source_revision_id: String,
    language: String,
    title: String,
    #[serde(default)]
    standfirst: String,
    #[serde(default)]
    summary: String,
    body_text: String,
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApproveForm {
    csrf: String,
    review_note: String,
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/admin/editor/story/{id}/translations",
            get(view).post(create),
        )
        .route(
            "/admin/editor/story/{id}/translations/{tid}/approve",
            post(approve),
        )
}

fn parse_body_lines(raw: &str) -> Result<Vec<ContentBlock>, AppError> {
    let mut blocks = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("[claim:") {
            let Some((cid, text)) = rest.split_once(']') else {
                return Err(AppError::Validation("Malformed [claim:ID] prefix."));
            };
            let cid = cid.trim();
            let text = text.trim();
            if !valid_claim_id(cid) || text.is_empty() {
                return Err(AppError::Validation(
                    "Invalid claim ID or empty claim text.",
                ));
            }
            blocks.push(ContentBlock::Claim {
                id: cid.to_owned(),
                text: text.to_owned(),
            });
        } else {
            blocks.push(ContentBlock::Paragraph {
                text: trimmed.to_owned(),
            });
        }
    }
    if blocks.is_empty() {
        return Err(AppError::Validation("Translation body cannot be empty."));
    }
    Ok(blocks)
}

async fn load_page(
    state: &AppState,
    session: &Session,
    story_id: &str,
    flash: Option<String>,
    error: Option<String>,
    form: Option<(&str, &str, &str, &str, &str, &str)>,
) -> Result<TranslationsPage, AppError> {
    if !valid_id(story_id) {
        return Err(AppError::Validation("Invalid story ID."));
    }
    let pool = state.editor_pool.as_ref().ok_or(AppError::Unavailable)?;
    let (mut tx, principal) =
        crate::auth::begin_authorised(pool, session, Permission::Edit).await?;
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT r.id, r.language \
         FROM news.stories s \
         JOIN news.story_revisions r ON r.id = COALESCE(s.published_revision_id, s.current_revision_id) \
         WHERE s.id = $1",
    )
    .bind(story_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::database("admin_translation_story", e))?;
    tx.commit()
        .await
        .map_err(|e| AppError::database("admin_translation_story_commit", e))?;
    let (source_revision_id, source_language) = row.ok_or(AppError::NotFound)?;

    let service = TranslationService::new(pool.clone());
    let list = service.list_for_story(session, story_id).await?;
    let items = list
        .into_iter()
        .map(|t| TranslationItem {
            id: t.id,
            source_revision_id: t.source_revision_id,
            source_revision_number: t.source_revision_number,
            language: t.language,
            number: t.number,
            title: t.title,
            method_label: t.method.label_fr(),
            state_label: t.review_state.label_fr(),
            is_stale: t.is_stale,
            can_approve: t.review_state == TranslationReviewState::Draft,
        })
        .collect();

    let (lang, title, standfirst, summary, body, note) = form.unwrap_or(("", "", "", "", "", ""));
    Ok(TranslationsPage {
        masthead: state.config.masthead.clone(),
        csrf: session.csrf().to_owned(),
        story_id: story_id.to_owned(),
        source_revision_id,
        source_language,
        is_publisher: principal.role() == Role::Publisher,
        flash,
        error,
        draft_language: lang.to_owned(),
        draft_title: title.to_owned(),
        draft_standfirst: standfirst.to_owned(),
        draft_summary: summary.to_owned(),
        draft_body: body.to_owned(),
        draft_note: note.to_owned(),
        items,
    })
}

async fn view(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    Path(id): Path<String>,
) -> Response {
    match load_page(&state, &session, &id, None, None, None).await {
        Ok(page) => render_template(StatusCode::OK, page),
        Err(err) => render(&state.config, Err(err)),
    }
}

async fn create(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    headers: HeaderMap,
    Path(id): Path<String>,
    form: Result<Form<CreateForm>, FormRejection>,
) -> Response {
    let Form(input) = match form {
        Ok(f) => f,
        Err(_) => return render(&state.config, Err(AppError::Validation("Invalid form."))),
    };
    let Some(auth) = &state.auth else {
        return failure(&state, AuthError::Unavailable);
    };
    if let Err(err) = auth.verify_csrf(&headers, &session, &input.csrf) {
        return failure(&state, err);
    }
    let Some(pool) = &state.editor_pool else {
        return render(&state.config, Err(AppError::Unavailable));
    };
    let body = match parse_body_lines(&input.body_text) {
        Ok(b) => b,
        Err(err) => {
            if let Err(auth_err) = auth.reauthorise(&session, Permission::Edit).await {
                return failure(&state, auth_err);
            }
            return match load_page(
                &state,
                &session,
                &id,
                None,
                Some(format!("{err:?}")),
                Some((
                    &input.language,
                    &input.title,
                    &input.standfirst,
                    &input.summary,
                    &input.body_text,
                    &input.note,
                )),
            )
            .await
            {
                Ok(page) => render_template(StatusCode::BAD_REQUEST, page),
                Err(e) => render(&state.config, Err(e)),
            };
        }
    };
    let service = TranslationService::new(pool.clone());
    let created = service
        .create_draft(
            &session,
            TranslationDraftInput {
                source_revision_id: input.source_revision_id.clone(),
                language: input.language.clone(),
                title: input.title.clone(),
                standfirst: (!input.standfirst.trim().is_empty()).then(|| input.standfirst.clone()),
                summary: (!input.summary.trim().is_empty()).then(|| input.summary.clone()),
                body,
                disagreements: Vec::new(),
                method: TranslationMethod::Manual,
                note: input.note.clone(),
            },
        )
        .await;
    match created {
        Ok(_) => match load_page(
            &state,
            &session,
            &id,
            Some(
                "Brouillon de traduction enregistré (non publié tant qu’il n’est pas approuvé)."
                    .into(),
            ),
            None,
            None,
        )
        .await
        {
            Ok(page) => render_template(StatusCode::CREATED, page),
            Err(e) => render(&state.config, Err(e)),
        },
        Err(err) => {
            if matches!(err, AppError::Forbidden) {
                return failure(&state, AuthError::Forbidden);
            }
            if let Err(auth_err) = auth.reauthorise(&session, Permission::Edit).await {
                return failure(&state, auth_err);
            }
            match load_page(
                &state,
                &session,
                &id,
                None,
                Some(format!("Impossible d’enregistrer le brouillon : {err:?}")),
                Some((
                    &input.language,
                    &input.title,
                    &input.standfirst,
                    &input.summary,
                    &input.body_text,
                    &input.note,
                )),
            )
            .await
            {
                Ok(page) => render_template(StatusCode::BAD_REQUEST, page),
                Err(e) => render(&state.config, Err(e)),
            }
        }
    }
}

async fn approve(
    State(state): State<AppState>,
    Extension(session): Extension<Session>,
    headers: HeaderMap,
    Path((id, tid)): Path<(String, String)>,
    form: Result<Form<ApproveForm>, FormRejection>,
) -> Response {
    let Form(input) = match form {
        Ok(f) => f,
        Err(_) => return render(&state.config, Err(AppError::Validation("Invalid form."))),
    };
    let Some(auth) = &state.auth else {
        return failure(&state, AuthError::Unavailable);
    };
    if let Err(err) = auth.verify_csrf(&headers, &session, &input.csrf) {
        return failure(&state, err);
    }
    let Some(pool) = &state.editor_pool else {
        return render(&state.config, Err(AppError::Unavailable));
    };
    let service = TranslationService::new(pool.clone());
    match service
        .approve_draft(&session, &tid, &input.review_note)
        .await
    {
        Ok(_) => match load_page(
            &state,
            &session,
            &id,
            Some("Traduction approuvée et publiée pour la révision liée.".into()),
            None,
            None,
        )
        .await
        {
            Ok(page) => render_template(StatusCode::OK, page),
            Err(e) => render(&state.config, Err(e)),
        },
        Err(err) => render(&state.config, Err(err)),
    }
}

fn render_template(status: StatusCode, page: TranslationsPage) -> Response {
    match page.render() {
        Ok(body) => (
            status,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            )],
            body,
        )
            .into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Template error").into_response(),
    }
}
