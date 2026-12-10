use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use cookie::Cookie;
use http_body_util::BodyExt;
use sqlx::PgPool;
use std::{borrow::Cow, sync::Arc};
use tower::ServiceExt;
use world_news::{
    auth::{self, AuthService, Role, Session},
    config::Config,
    domain::EditorialPolicy,
    editions::{
        WarningKind,
        drafts::{Drafts, EntryInput},
    },
    error::AppError,
    persistence,
    taxonomy::Taxonomy,
    web,
};
use zeroize::Zeroizing;
const PASSWORD: &str = "synthetic edition draft passphrase";
fn config(reader: &str, writer: Option<&str>) -> Config {
    Config::from_lookup(|key| match key {
        "DATABASE_URL" => Some(reader.into()),
        "EDITOR_DATABASE_URL" => writer.map(str::to_owned),
        "NEWS_ADMIN_ENABLED" => Some(if writer.is_some() { "true" } else { "false" }.into()),
        "PUBLIC_URL" => Some("https://news.invalid".into()),
        _ => None,
    })
    .unwrap()
}
async fn login_as(app: &Router, auth: &AuthService, username: &str) -> (Session, String, String) {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("username", username)
        .append_pair("password", PASSWORD)
        .finish();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/admin/login")
                .header(header::ORIGIN, "https://news.invalid")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()["x-robots-tag"], "noindex");
    let mut csrf = String::new();
    let cookie = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|h| {
            let c = Cookie::parse(h.to_str().unwrap()).unwrap();
            if c.name().ends_with("csrf") {
                csrf = c.value().to_owned();
            }
            format!("{}={}", c.name(), c.value())
        })
        .collect::<Vec<_>>()
        .join("; ");
    assert!(!csrf.is_empty());
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, cookie.parse().unwrap());
    (auth.authenticate(&headers).await.unwrap(), cookie, csrf)
}
async fn login(app: &Router, auth: &AuthService) -> Session {
    login_as(app, auth, "edition-editor").await.0
}
async fn http_get(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder().method("GET").uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = String::from_utf8(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    (status, headers, body)
}
async fn http_post(
    app: &Router,
    uri: &str,
    cookie: &str,
    pairs: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let encoded = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter().copied())
        .finish();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header(header::COOKIE, cookie)
                .header(header::ORIGIN, "https://news.invalid")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(encoded))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = String::from_utf8(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    (status, headers, body)
}
async fn seed(pool: &PgPool, id: &str, published: bool) {
    // Owner-only synthetic publications isolate selection from the article workflow tests.
    let revision = format!("revision-{id}");
    sqlx::query("INSERT INTO news.stories(id) VALUES ($1)")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO news.story_revisions(id,story_id,number,title,body,language,format,kind,actor_id,topics,geography) VALUES ($1,$2,1,$2,$3,'fr','brief','reporting','synthetic-owner',ARRAY['society'],ARRAY['be'])")
        .bind(&revision).bind(id).bind(sqlx::types::Json(serde_json::json!([{"type":"paragraph","text":std::iter::repeat_n("mot",80).collect::<Vec<_>>().join(" ")}]))).execute(pool).await.unwrap();
    if published {
        sqlx::query("INSERT INTO news.publication_events(story_id,revision_id,actor_id,action,public_reason) VALUES ($1,$2,'synthetic-owner','published','PUBLIC-SYNTHETIC-PUBLICATION')").bind(id).bind(&revision).execute(pool).await.unwrap();
        sqlx::query("UPDATE news.stories SET current_revision_id=$2,published_revision_id=$2,state='published' WHERE id=$1").bind(id).bind(&revision).execute(pool).await.unwrap();
    } else {
        sqlx::query("UPDATE news.stories SET current_revision_id=$2 WHERE id=$1")
            .bind(id)
            .bind(&revision)
            .execute(pool)
            .await
            .unwrap();
    }
}
fn entry(id: &str, version: i64) -> EntryInput {
    EntryInput {
        story_id: id.into(),
        revision_id: format!("revision-{id}"),
        section: "belgium".into(),
        expected_story_version: version,
    }
}
#[tokio::test]
#[ignore = "requires a disposable database; use scripts/test_database.py"]
async fn edition_drafts_fence_selection_preserve_history_and_never_publish() {
    let database = std::env::var("WORLDNEWS_TEST_DATABASE_URL").unwrap();
    let mut url = url::Url::parse(&database).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert!(url.path().starts_with("/worldnews_disposable_") && url.path().ends_with("_editions"));
    assert_eq!(
        std::env::var("WORLDNEWS_TEST_ALLOW_RESET").as_deref(),
        Ok("1")
    );
    let owner = persistence::pool(&config(&database, None));
    let previous = sqlx::migrate::Migrator {
        migrations: Cow::Owned(
            persistence::MIGRATOR
                .iter()
                .filter(|m| m.version <= 18)
                .cloned()
                .collect(),
        ),
        ..sqlx::migrate::Migrator::DEFAULT
    };
    persistence::migrate_with(&owner, &previous).await.unwrap();
    seed(&owner, "alpha", true).await;
    seed(&owner, "beta", true).await;
    seed(&owner, "private", false).await;
    sqlx::raw_sql("INSERT INTO news.editions(id,edition_date,publication_timezone) VALUES ('historical-edition','2026-01-01','Europe/Brussels');INSERT INTO news.edition_entries(edition_id,story_id,revision_id,section,position,is_lead) VALUES ('historical-edition','alpha','revision-alpha','belgium',0,true);UPDATE news.editions SET state='published',published_at=now() WHERE id='historical-edition';CREATE ROLE fixture_edition_reader LOGIN PASSWORD 'synthetic-edition-reader';GRANT USAGE ON SCHEMA news TO fixture_edition_reader;GRANT SELECT ON news.schema_version,news.public_editions,news.public_edition_entries,news.public_stories,news.public_revisions,news.public_notices,news.public_citations,news.public_translations TO fixture_edition_reader;").execute(&owner).await.unwrap();
    persistence::migrate(&owner).await.unwrap();
    assert!(persistence::schema_available(&owner).await);
    let preserved:(i64,Option<i64>)=sqlx::query_as("SELECT e.lock_version,m.prepared_story_version FROM news.editions e JOIN news.edition_entries m ON m.edition_id=e.id WHERE e.id='historical-edition'").fetch_one(&owner).await.unwrap();
    assert_eq!(preserved, (0, None)); // No invented import author or prepared story fence.
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM news.edition_actions")
            .fetch_one(&owner)
            .await
            .unwrap(),
        0
    );
    auth::bootstrap(
        &owner,
        "edition-editor",
        Role::Editor,
        Zeroizing::new(PASSWORD.into()),
    )
    .await
    .unwrap();
    sqlx::raw_sql("CREATE ROLE fixture_edition_writer LOGIN PASSWORD 'synthetic-edition-writer';GRANT USAGE ON SCHEMA news TO fixture_edition_writer;
        GRANT SELECT ON news.schema_version,news.admin_users,news.admin_sessions,news.editions,news.edition_entries,news.edition_actions,news.stories,news.story_revisions,news.publication_events TO fixture_edition_writer;
        GRANT UPDATE(failed_attempts,locked_until) ON news.admin_users TO fixture_edition_writer;GRANT UPDATE(revoked_at) ON news.admin_sessions TO fixture_edition_writer;
        GRANT INSERT ON news.admin_sessions,news.admin_audit,news.editions,news.edition_entries,news.edition_actions TO fixture_edition_writer;
        GRANT DELETE ON news.edition_entries TO fixture_edition_writer;
        GRANT UPDATE(lock_version) ON news.editions,news.stories TO fixture_edition_writer;
        GRANT USAGE ON SEQUENCE news.admin_audit_id_seq,news.edition_actions_id_seq TO fixture_edition_writer;").execute(&owner).await.unwrap();
    url.set_username("fixture_edition_reader").unwrap();
    url.set_password(Some("synthetic-edition-reader")).unwrap();
    let reader_url = url.to_string();
    url.set_username("fixture_edition_writer").unwrap();
    url.set_password(Some("synthetic-edition-writer")).unwrap();
    let writer_url = url.to_string();
    let config = Arc::new(config(&reader_url, Some(&writer_url)));
    let reader = persistence::pool(&config);
    let writer = persistence::editor_pool(&config).unwrap();
    let app = web::router_with_editor(config.clone(), reader.clone(), Some(writer.clone()));
    let auth = AuthService::new(
        writer.clone(),
        &url::Url::parse("https://news.invalid").unwrap(),
    );
    let session = login(&app, &auth).await;
    let drafts = Drafts::new(
        writer.clone(),
        Arc::new(config.editorial.clone()),
        Arc::new(config.taxonomy.clone()),
    );
    for year in [0, 10000] {
        let day = chrono::NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
        assert!(matches!(
            drafts.create(&session, day, "PRIVATE-INVALID-DATE").await,
            Err(AppError::Validation(_))
        ));
    }
    let day = "2026-11-17".parse().unwrap();
    let head = drafts
        .create(&session, day, "PRIVATE-EDITION-CREATE")
        .await
        .unwrap();
    assert_eq!(head.lock_version, 1);
    assert_eq!(head.state, "draft");
    assert!(matches!(
        drafts.create(&session, day, "PRIVATE-DUPLICATE").await,
        Err(AppError::Conflict)
    ));
    assert!(
        drafts
            .get(&session, &head.id)
            .await
            .unwrap()
            .preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::Empty)
    );
    assert!(matches!(
        drafts
            .save(
                &session,
                &head.id,
                1,
                &[entry("private", 0)],
                Some("private"),
                "PRIVATE-NO-AUTO-PUBLISH"
            )
            .await,
        Err(AppError::Conflict)
    ));
    assert!(matches!(
        drafts
            .save(
                &session,
                &head.id,
                1,
                &[entry("alpha", 0), entry("alpha", 0)],
                Some("alpha"),
                "PRIVATE-DUPLICATE"
            )
            .await,
        Err(AppError::Validation(_))
    ));
    let mut bad = entry("alpha", 0);
    bad.section = "invented".into();
    assert!(matches!(
        drafts
            .save(
                &session,
                &head.id,
                1,
                &[bad],
                Some("alpha"),
                "PRIVATE-INVALID-SECTION"
            )
            .await,
        Err(AppError::Validation(_))
    ));
    let selections = vec![entry("beta", 0), entry("alpha", 0)];
    let (a, b) = tokio::join!(
        drafts.save(
            &session,
            &head.id,
            1,
            &selections,
            Some("alpha"),
            "PRIVATE-CONCURRENT-A"
        ),
        drafts.save(
            &session,
            &head.id,
            1,
            &selections,
            Some("alpha"),
            "PRIVATE-CONCURRENT-B"
        )
    );
    assert!(matches!(
        (&a, &b),
        (Ok(_), Err(AppError::Conflict)) | (Err(AppError::Conflict), Ok(_))
    ));
    let stored = drafts.get(&session, &head.id).await.unwrap();
    assert_eq!(stored.head.lock_version, 2);
    assert_eq!(
        stored
            .entries
            .iter()
            .map(|e| e.story_id.as_str())
            .collect::<Vec<_>>(),
        ["beta", "alpha"]
    );
    assert!(!stored.entries[0].is_lead);
    assert!(stored.entries[1].is_lead);
    assert_eq!(stored.preview.total_words, 160);
    let history = drafts.history(&session, &head.id, None).await.unwrap();
    assert_eq!(history.len(), 2);
    assert!(
        history
            .iter()
            .all(|a| a.actor_id == session.principal().id())
    );
    assert_eq!(
        drafts
            .history(&session, &head.id, Some(history[1].id))
            .await
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM news.public_editions")
            .fetch_one(&reader)
            .await
            .unwrap(),
        1
    );
    assert!(
        sqlx::query("SELECT * FROM news.edition_actions")
            .fetch_all(&reader)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("SELECT * FROM news.edition_entries")
            .fetch_all(&reader)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE news.edition_actions SET reason='changed'")
            .execute(&owner)
            .await
            .is_err()
    );
    assert!(matches!(
        drafts
            .save(
                &session,
                "historical-edition",
                0,
                &[],
                None,
                "PRIVATE-NO-ARCHIVE-REWRITE"
            )
            .await,
        Err(AppError::Conflict)
    ));
    let historical = drafts.get(&session, "historical-edition").await.unwrap();
    assert!(
        historical
            .preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::StaleSelection)
    );
    // Inject failure after membership replacement to prove the entire change rolls back.
    sqlx::raw_sql("CREATE FUNCTION news.fixture_fail_edition_audit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.action='saved' THEN RAISE EXCEPTION 'synthetic audit failure' USING ERRCODE='23514';END IF;RETURN NEW;END $$;CREATE TRIGGER fixture_edition_failure BEFORE INSERT ON news.edition_actions FOR EACH ROW EXECUTE FUNCTION news.fixture_fail_edition_audit();").execute(&owner).await.unwrap();
    assert!(
        drafts
            .save(
                &session,
                &head.id,
                2,
                &[entry("alpha", 0)],
                Some("alpha"),
                "PRIVATE-ROLLBACK"
            )
            .await
            .is_err()
    );
    sqlx::raw_sql("DROP TRIGGER fixture_edition_failure ON news.edition_actions")
        .execute(&owner)
        .await
        .unwrap();
    let after = drafts.get(&session, &head.id).await.unwrap();
    assert_eq!(after.head.lock_version, 2);
    assert_eq!(after.entries.len(), 2);
    assert_eq!(
        drafts
            .history(&session, &head.id, None)
            .await
            .unwrap()
            .len(),
        2
    );
    sqlx::query("UPDATE news.stories SET lock_version=lock_version+1 WHERE id='alpha'")
        .execute(&owner)
        .await
        .unwrap();
    assert!(
        drafts
            .get(&session, &head.id)
            .await
            .unwrap()
            .preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::StaleSelection)
    );
    assert!(matches!(
        drafts
            .save(
                &session,
                &head.id,
                2,
                &selections,
                Some("alpha"),
                "PRIVATE-STALE-STORY"
            )
            .await,
        Err(AppError::Conflict)
    ));
    let refreshed = drafts
        .save(
            &session,
            &head.id,
            2,
            &[entry("alpha", 1), entry("beta", 0)],
            Some("beta"),
            "PRIVATE-EXPLICIT-REFRESH",
        )
        .await
        .unwrap();
    assert_eq!(refreshed.lock_version, 3);
    let changed = drafts.get(&session, &head.id).await.unwrap();
    assert!(
        !changed
            .preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::StaleSelection)
    );
    assert!(changed.entries[1].is_lead);
    sqlx::raw_sql("INSERT INTO news.publication_events(story_id,revision_id,actor_id,action,public_reason) VALUES ('beta','revision-beta','synthetic-owner','withdrawn','PUBLIC-SYNTHETIC-WITHDRAWAL');UPDATE news.stories SET state='withdrawn',lock_version=lock_version+1 WHERE id='beta';").execute(&owner).await.unwrap();
    assert!(
        drafts
            .get(&session, &head.id)
            .await
            .unwrap()
            .preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::StaleSelection)
    );
    assert!(matches!(
        drafts
            .save(
                &session,
                &head.id,
                3,
                &[entry("beta", 1)],
                Some("beta"),
                "PRIVATE-WITHDRAWN"
            )
            .await,
        Err(AppError::Conflict)
    ));
    let empty = drafts
        .save(&session, &head.id, 3, &[], None, "PRIVATE-EMPTY-DRAFT")
        .await
        .unwrap();
    assert_eq!(empty.lock_version, 4);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM news.public_editions")
            .fetch_one(&reader)
            .await
            .unwrap(),
        1
    );
    let bad = Drafts::new(
        writer.clone(),
        Arc::new({
            let mut p = EditorialPolicy::repository();
            p.publication_timezone = "UTC".into();
            p
        }),
        Arc::new(Taxonomy::repository()),
    );
    assert!(matches!(
        bad.save(&session, &head.id, 4, &[], None, "PRIVATE-TIMEZONE-DRIFT")
            .await,
        Err(AppError::Validation(_))
    ));
    assert!(
        bad.get(&session, &head.id)
            .await
            .unwrap()
            .preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::PublicationTimezone)
    );
    // A real import event records bookkeeping, not the original publication instant.
    let plan = world_news::legacy::plan_bytes(
        include_bytes!("../../../fixtures/legacy-stories.json"),
        "Europe/Brussels",
    )
    .unwrap();
    assert_eq!(
        world_news::legacy::apply(&owner, &plan)
            .await
            .unwrap()
            .inserted,
        3
    );
    let (legacy_revision, legacy_version): (String, i64) = sqlx::query_as(
        "SELECT published_revision_id,lock_version FROM news.stories WHERE id='legacy-a'",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    let legacy_head = drafts
        .create(
            &session,
            "2026-11-19".parse().unwrap(),
            "PRIVATE-LEGACY-SELECTION",
        )
        .await
        .unwrap();
    drafts
        .save(
            &session,
            &legacy_head.id,
            1,
            &[EntryInput {
                story_id: "legacy-a".into(),
                revision_id: legacy_revision,
                section: "international".into(),
                expected_story_version: legacy_version,
            }],
            Some("legacy-a"),
            "PRIVATE-EXPLICIT-LEGACY-SELECTION",
        )
        .await
        .unwrap();
    let legacy = drafts.get(&session, &legacy_head.id).await.unwrap();
    assert!(
        legacy
            .preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::UnknownPublicationTime)
    );
    assert!(!legacy.preview.warnings.iter().any(|w| matches!(
        w.kind,
        WarningKind::StalePublication | WarningKind::FuturePublication
    )));
    // The draft writer receives no edition-publication column authority.
    assert!(
        sqlx::query("UPDATE news.editions SET state='published',published_at=now() WHERE id=$1")
            .bind(&head.id)
            .execute(&writer)
            .await
            .is_err()
    );
    seed(&owner, "oversized", true).await;
    sqlx::query("INSERT INTO news.story_revisions(id,story_id,number,title,body,language,format,kind,actor_id) VALUES ('revision-oversized-body','oversized',2,'Synthetic oversized stored body',jsonb_build_array(jsonb_build_object('type','paragraph','text',repeat('x',9*1024*1024))),'fr','analysis','reporting','synthetic-owner')").execute(&owner).await.unwrap();
    sqlx::raw_sql("INSERT INTO news.publication_events(story_id,revision_id,actor_id,action,public_reason) VALUES ('oversized','revision-oversized-body','synthetic-owner','corrected','PUBLIC-SYNTHETIC-OVERSIZED');UPDATE news.stories SET current_revision_id='revision-oversized-body',published_revision_id='revision-oversized-body' WHERE id='oversized';").execute(&owner).await.unwrap();
    let mut oversized = entry("oversized", 0);
    oversized.revision_id = "revision-oversized-body".into();
    assert!(matches!(
        drafts
            .save(
                &session,
                &head.id,
                4,
                &[oversized],
                Some("oversized"),
                "PRIVATE-BODY-BOUND"
            )
            .await,
        Err(AppError::Validation(
            "Edition preview exceeds its body-byte bound."
        ))
    ));
    let unchanged = drafts.get(&session, &head.id).await.unwrap();
    assert_eq!(unchanged.head.lock_version, 4);
    assert!(unchanged.entries.is_empty());
    // Bounded navigation and retained choices are private, nonpersistent observations.
    for day in 1..=25 {
        drafts
            .create(
                &session,
                chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
                "PRIVATE-PAGED-DRAFT",
            )
            .await
            .unwrap();
        seed(&owner, &format!("choice-{day:02}"), true).await;
    }
    let page = drafts
        .cards(&session, world_news::editions::drafts::Filter::Drafts, None)
        .await
        .unwrap();
    assert_eq!(page.items.len(), 20);
    assert!(page.items.iter().all(|c| c.state == "draft"));
    let older = drafts
        .cards(
            &session,
            world_news::editions::drafts::Filter::Drafts,
            page.next.as_ref(),
        )
        .await
        .unwrap();
    assert!(!older.items.is_empty());
    assert!(
        older
            .items
            .iter()
            .all(|c| !page.items.iter().any(|p| p.id == c.id))
    );
    let mut cursor = None;
    let mut ids = std::collections::BTreeSet::new();
    for _ in 0..5 {
        let page = drafts
            .cards(
                &session,
                world_news::editions::drafts::Filter::All,
                cursor.as_ref(),
            )
            .await
            .unwrap();
        for card in page.items {
            assert!(ids.insert(card.id));
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    assert!(cursor.is_none());
    assert!(ids.contains("historical-edition"));
    assert!(ids.contains(&head.id));
    let keep = vec!["private".to_owned(), "beta".to_owned()];
    let choices = drafts.story_choices(&session, None, &keep).await.unwrap();
    assert_eq!(choices.items.len(), 22);
    assert!(choices.next.is_some());
    let private = choices.items.iter().find(|c| c.id == "private").unwrap();
    assert_eq!(private.state, world_news::editorial::PublicState::Draft);
    assert!(private.title.is_none());
    assert!(private.revision_id.is_none());
    assert_eq!(
        choices.items.iter().find(|c| c.id == "beta").unwrap().state,
        world_news::editorial::PublicState::Withdrawn
    );
    let next = drafts
        .story_choices(&session, choices.next.as_deref(), &keep)
        .await
        .unwrap();
    assert!(
        next.items
            .iter()
            .filter(|c| c.state == world_news::editorial::PublicState::Published)
            .all(|c| !choices.items.iter().any(|p| p.id == c.id))
    );
    assert!(next.items.iter().any(|c| c.id == "beta"));
    assert!(next.items.iter().any(|c| c.id == "private"));
    let count_before: i64 = sqlx::query_scalar("SELECT count(*) FROM news.edition_actions")
        .fetch_one(&owner)
        .await
        .unwrap();
    let duplicate = drafts
        .prepare(
            &session,
            &[entry("alpha", 1), entry("alpha", 1)],
            Some("alpha"),
        )
        .await
        .unwrap();
    assert!(
        duplicate
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::DuplicateStory)
    );
    assert!(
        duplicate
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::MissingLead)
    );
    let stale = drafts
        .prepare(&session, &[entry("alpha", 0)], Some("alpha"))
        .await
        .unwrap();
    assert!(
        stale
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::StaleSelection)
    );
    let private = drafts
        .prepare(&session, &[entry("private", 0)], Some("private"))
        .await
        .unwrap();
    assert!(
        private
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::StaleSelection)
    );
    assert!(
        private
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::UnknownPublicationTime)
    );
    let mut forged = entry("alpha", 1);
    forged.revision_id = "revision-beta".into();
    assert!(matches!(
        drafts.prepare(&session, &[forged], Some("alpha")).await,
        Err(AppError::Validation(_))
    ));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM news.edition_actions")
            .fetch_one(&owner)
            .await
            .unwrap(),
        count_before
    );
    assert!(
        drafts
            .get(&session, &head.id)
            .await
            .unwrap()
            .entries
            .is_empty()
    );

    // Review fix verification: legacy-imported editions with non-taxonomy sections remain inspectable.
    let imported_edition_id: String = sqlx::query_scalar(
        "SELECT id FROM news.editions WHERE edition_date='2026-01-10' AND state='published' LIMIT 1",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    let imported_draft = drafts.get(&session, &imported_edition_id).await.unwrap();
    assert!(
        imported_draft
            .preview
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::UnknownSection)
    );

    // Review fix verification (Migration 20): silent unpublication and source deletion are rejected.
    assert!(
        sqlx::query(
            "UPDATE news.stories SET state='draft',published_revision_id=NULL WHERE id='alpha'"
        )
        .execute(&owner)
        .await
        .is_err()
    );
    assert!(
        sqlx::query("DELETE FROM news.sources WHERE id IN (SELECT id FROM news.sources LIMIT 1)")
            .execute(&owner)
            .await
            .is_err()
    );

    // #30 + #31 HTTP UI & transactional snapshot publication journey with separate editor/publisher roles.
    auth::bootstrap(
        &owner,
        "edition-publisher",
        Role::Publisher,
        Zeroizing::new(PASSWORD.into()),
    )
    .await
    .unwrap();
    // Grant publication column updates on news.editions to a dedicated publisher DB role.
    sqlx::raw_sql(
        "CREATE ROLE fixture_edition_publisher LOGIN PASSWORD 'synthetic-edition-publisher';\
         GRANT USAGE ON SCHEMA news TO fixture_edition_publisher;\
         GRANT SELECT ON news.schema_version,news.admin_users,news.admin_sessions,news.editions,news.edition_entries,news.edition_actions,news.stories,news.story_revisions,news.publication_events TO fixture_edition_publisher;\
         GRANT UPDATE(failed_attempts,locked_until) ON news.admin_users TO fixture_edition_publisher;\
         GRANT UPDATE(revoked_at) ON news.admin_sessions TO fixture_edition_publisher;\
         GRANT INSERT ON news.admin_sessions,news.admin_audit,news.editions,news.edition_entries,news.edition_actions TO fixture_edition_publisher;\
         GRANT DELETE ON news.edition_entries TO fixture_edition_publisher;\
         GRANT UPDATE(state,published_at,lock_version) ON news.editions TO fixture_edition_publisher;\
         GRANT UPDATE(lock_version) ON news.stories TO fixture_edition_publisher;\
         GRANT USAGE ON SEQUENCE news.admin_audit_id_seq,news.edition_actions_id_seq TO fixture_edition_publisher;",
    )
    .execute(&owner)
    .await
    .unwrap();
    let mut pub_url = url::Url::parse(&database).unwrap();
    pub_url.set_username("fixture_edition_publisher").unwrap();
    pub_url
        .set_password(Some("synthetic-edition-publisher"))
        .unwrap();
    let pub_config = Arc::new(self::config(&reader_url, Some(pub_url.as_str())));
    let pub_writer = persistence::editor_pool(&pub_config).unwrap();
    let pub_app =
        web::router_with_editor(pub_config.clone(), reader.clone(), Some(pub_writer.clone()));
    let pub_auth = AuthService::new(
        pub_writer.clone(),
        &url::Url::parse("https://news.invalid").unwrap(),
    );
    let (_editor_session, editor_cookie, editor_csrf) =
        login_as(&pub_app, &pub_auth, "edition-editor").await;
    let (_publisher_session, publisher_cookie, publisher_csrf) =
        login_as(&pub_app, &pub_auth, "edition-publisher").await;

    // Board requires auth and emits X-Robots-Tag: noindex on 200 OK.
    assert_eq!(
        http_get(&pub_app, "/admin/editions", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, headers, body) = http_get(&pub_app, "/admin/editions", Some(&editor_cookie)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["x-robots-tag"], "noindex");
    assert!(body.contains("Créer un brouillon d’édition"));

    // Create a new draft edition via POST /admin/editions.
    let (status, headers, _) = http_post(
        &pub_app,
        "/admin/editions",
        &editor_cookie,
        &[
            ("csrf", editor_csrf.as_str()),
            ("date", "2026-11-25"),
            ("reason", "PRIVATE-UI-EDITION-CREATE"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let created_path = headers["location"].to_str().unwrap().to_owned();
    assert!(created_path.starts_with("/admin/editions/"));

    // Duplicate date returns 409 Conflict with preserved input.
    let (status, _, body) = http_post(
        &pub_app,
        "/admin/editions",
        &editor_cookie,
        &[
            ("csrf", editor_csrf.as_str()),
            ("date", "2026-11-25"),
            ("reason", "PRIVATE-UI-DUPLICATE-KEEP"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.contains("PRIVATE-UI-DUPLICATE-KEEP"));

    // Nonpersistent add + preview writes zero actions and shows composition warnings.
    let actions_before: i64 = sqlx::query_scalar("SELECT count(*) FROM news.edition_actions")
        .fetch_one(&owner)
        .await
        .unwrap();
    let (status, _, body) = http_post(
        &pub_app,
        &created_path,
        &editor_cookie,
        &[
            ("csrf", editor_csrf.as_str()),
            ("version", "1"),
            ("rows", "0"),
            ("choices_after", ""),
            ("reason", "PRIVATE-PREVIEW-NOTE"),
            ("intent", "add:alpha"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Prévisualisation non enregistrée"));
    assert!(body.contains("PRIVATE-PREVIEW-NOTE"));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM news.edition_actions")
            .fetch_one(&owner)
            .await
            .unwrap(),
        actions_before
    );

    // Save two stories in explicit order (choice-01 first, alpha second and chosen as lead).
    let (status, _, _) = http_post(
        &pub_app,
        &created_path,
        &editor_cookie,
        &[
            ("csrf", editor_csrf.as_str()),
            ("version", "1"),
            ("rows", "2"),
            ("choices_after", ""),
            ("story_0", "choice-01"),
            ("revision_0", "revision-choice-01"),
            ("section_0", "international"),
            ("story_version_0", "0"),
            ("story_1", "alpha"),
            ("revision_1", "revision-alpha"),
            ("section_1", "belgium"),
            ("story_version_1", "1"),
            ("lead", "alpha"),
            ("reason", "PRIVATE-UI-SAVE-SELECTION"),
            ("intent", "save"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);

    // Editor cannot publish an edition (403 Forbidden).
    let publish_path = format!("{created_path}/publish");
    let (status, _, _) = http_post(
        &pub_app,
        &publish_path,
        &editor_cookie,
        &[
            ("csrf", editor_csrf.as_str()),
            ("version", "2"),
            ("reason", "EDITOR-CANNOT-PUBLISH"),
            ("confirm_warnings", "yes"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Publisher must explicitly confirm composition warnings (2 stories < min_stories=3).
    let (status, _, body) = http_post(
        &pub_app,
        &publish_path,
        &publisher_cookie,
        &[
            ("csrf", publisher_csrf.as_str()),
            ("version", "2"),
            ("reason", "PUBLIC-PARTIAL-UNCONFIRMED"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("PUBLIC-PARTIAL-UNCONFIRMED"));

    // Publisher explicitly confirms warnings and publishes the immutable edition snapshot.
    let (status, _, _) = http_post(
        &pub_app,
        &publish_path,
        &publisher_cookie,
        &[
            ("csrf", publisher_csrf.as_str()),
            ("version", "2"),
            ("reason", "PUBLIC-EDITION-PUBLISH"),
            ("confirm_warnings", "yes"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);

    // Subsequent edit or duplicate publication of the published edition is rejected (409 Conflict).
    let (status, _, _) = http_post(
        &pub_app,
        &publish_path,
        &publisher_cookie,
        &[
            ("csrf", publisher_csrf.as_str()),
            ("version", "3"),
            ("reason", "PUBLIC-DUPLICATE-PUBLISH"),
            ("confirm_warnings", "yes"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Public edition page shows explicit order, lead badge, reading-time estimate, and snapshot links.
    let (status, _, public_ed) = http_get(&pub_app, "/edition/2026-11-25", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(public_ed.contains("Temps de lecture estimé"));
    assert!(public_ed.contains("À la une"));
    assert!(public_ed.contains("/story/choice-01?revision=revision-choice-01"));
    assert!(public_ed.contains("/story/alpha?revision=revision-alpha"));
    assert!(
        public_ed.find("choice-01").unwrap() < public_ed.find("alpha").unwrap(),
        "explicit order preserved on public edition"
    );

    // Correct choice-01 and withdraw alpha; verify historical snapshot overlays without erasing archive.
    sqlx::raw_sql(
        "INSERT INTO news.story_revisions(id,story_id,number,title,body,language,format,kind,actor_id) \
         VALUES ('revision-choice-01-v2','choice-01',2,'Choice 01 Corrected','[{\"type\":\"paragraph\",\"text\":\"Texte corrige.\"}]','fr','brief','reporting','synthetic-owner');\
         INSERT INTO news.publication_events(story_id,revision_id,actor_id,action,public_reason) \
         VALUES ('choice-01','revision-choice-01-v2','synthetic-owner','corrected','PUBLIC-CORRECTION-SNAPSHOT');\
         UPDATE news.stories SET current_revision_id='revision-choice-01-v2',published_revision_id='revision-choice-01-v2',lock_version=lock_version+1 WHERE id='choice-01';\
         INSERT INTO news.publication_events(story_id,revision_id,actor_id,action,public_reason) \
         VALUES ('alpha','revision-alpha','synthetic-owner','withdrawn','PUBLIC-WITHDRAWAL-SNAPSHOT');\
         UPDATE news.stories SET state='withdrawn',lock_version=lock_version+1 WHERE id='alpha';",
    )
    .execute(&owner)
    .await
    .unwrap();

    let (status, _, after_overlay) = http_get(&pub_app, "/edition/2026-11-25", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(after_overlay.contains("/story/choice-01?revision=revision-choice-01"));
    assert!(after_overlay.contains("Corrigé depuis cette édition"));
    assert!(after_overlay.contains("Lire la version actuelle"));
    assert!(after_overlay.contains("Article retiré"));
    assert!(after_overlay.contains("PUBLIC-WITHDRAWAL-SNAPSHOT"));
    assert!(after_overlay.contains("Voir l’avis de retrait"));

    let (status, _, rev_page) = http_get(
        &pub_app,
        "/story/choice-01?revision=revision-choice-01",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(rev_page.contains("Une version corrigée plus récente existe"));
    assert!(rev_page.contains("PUBLIC-CORRECTION-SNAPSHOT"));

    let (status, _, withdrawn_page) = http_get(&pub_app, "/story/alpha", None).await;
    assert_eq!(status, StatusCode::GONE);
    assert!(withdrawn_page.contains("PUBLIC-WITHDRAWAL-SNAPSHOT"));
    assert!(!withdrawn_page.contains("<article"));

    pub_writer.close().await;

    auth::disable(&owner, "edition-editor").await.unwrap();
    assert!(matches!(
        drafts.get(&session, &head.id).await,
        Err(AppError::Forbidden)
    ));
    assert!(matches!(
        drafts
            .create(&session, "2026-11-18".parse().unwrap(), "PRIVATE-REVOKED")
            .await,
        Err(AppError::Forbidden)
    ));
    assert!(matches!(
        drafts
            .cards(&session, world_news::editions::drafts::Filter::Drafts, None)
            .await,
        Err(AppError::Forbidden)
    ));
    assert!(matches!(
        drafts.story_choices(&session, None, &[]).await,
        Err(AppError::Forbidden)
    ));
    assert!(matches!(
        drafts.prepare(&session, &[], None).await,
        Err(AppError::Forbidden)
    ));
    reader.close().await;
    writer.close().await;
    owner.close().await;
}
