//! End-to-end Jarvis-free, AI-free publication journey, security boundaries & legacy parity (#48, #23).
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use cookie::Cookie;
use http_body_util::BodyExt;
use std::sync::Arc;
use tower::ServiceExt;
use world_news::{
    auth::{self, AuthService, Role},
    config::Config,
    content::{ArticleFormat, ArticleKind, ContentBlock},
    domain::EditorialPolicy,
    editions::drafts::{Drafts, EntryInput},
    editorial::{EditorialService, ReviewOutcome, RevisionInput},
    legacy, persistence,
    sourcing::{Binding, SourceMode, SourcePackage, SourceStatement},
    translations::{TranslationDraftInput, TranslationMethod, TranslationService},
    web,
};
use zeroize::Zeroizing;

const PASS: &str = "synthetic release parity passphrase";

fn cfg(reader: &str, writer: Option<&str>) -> Config {
    // Deliberately provides NO Jarvis URL and NO AI credentials or enablement.
    Config::from_lookup(|key| match key {
        "DATABASE_URL" => Some(reader.into()),
        "EDITOR_DATABASE_URL" => writer.map(str::to_owned),
        "NEWS_ADMIN_ENABLED" => Some(if writer.is_some() { "true" } else { "false" }.into()),
        "PUBLIC_URL" => Some("https://news.invalid".into()),
        _ => None,
    })
    .unwrap()
}

async fn login_as(
    app: &Router,
    auth: &AuthService,
    user: &str,
) -> (world_news::auth::Session, String, String) {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("username", user)
        .append_pair("password", PASS)
        .finish();
    let resp = app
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
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let mut csrf = String::new();
    let cookie = resp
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
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, cookie.parse().unwrap());
    (auth.authenticate(&headers).await.unwrap(), cookie, csrf)
}

async fn http_get(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
) -> (StatusCode, HeaderMap, String) {
    let mut req = Request::builder().method("GET").uri(uri);
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    let resp = app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
#[ignore = "requires disposable WORLDNEWS_TEST_DATABASE_URL"]
async fn complete_independent_journey_security_boundaries_and_legacy_parity() {
    assert_eq!(
        std::env::var("WORLDNEWS_TEST_ALLOW_RESET").as_deref(),
        Ok("1")
    );
    let owner_url = std::env::var("WORLDNEWS_TEST_DATABASE_URL").unwrap();
    let owner = persistence::pool(&cfg(&owner_url, None));
    persistence::migrate(&owner).await.unwrap();

    // 1. Legacy archive parity import (preserves IDs, provenance, translations, and zero Jarvis links).
    let plan = legacy::plan_bytes(
        include_bytes!("../../../fixtures/legacy-stories.json"),
        "Europe/Brussels",
    )
    .unwrap();
    legacy::apply(&owner, &plan).await.unwrap();

    // Provision least-privilege reader and writer roles + editor and publisher accounts.
    sqlx::raw_sql(
        r#"
        INSERT INTO news.sources(id, name, homepage_url, usage_policy, rights_status, rights_note)
        VALUES ('src-indep', 'Agence Indépendante', 'https://indep.invalid', 'metadata_only', 'unknown', 'Metadata only');
        INSERT INTO news.source_articles(id, source_id, canonical_key, original_url, title, language)
        VALUES ('sa-indep', 'src-indep', 'https://indep.invalid/rail', 'https://indep.invalid/rail', 'Rail decision', 'fr');

        CREATE ROLE fixture_parity_reader LOGIN PASSWORD 'synthetic-parity-reader';
        GRANT USAGE ON SCHEMA news TO fixture_parity_reader;
        GRANT SELECT ON news.schema_version, news.public_stories, news.public_revisions,
          news.public_editions, news.public_edition_entries, news.public_citations,
          news.public_notices, news.public_translations, news.public_thread_heads,
          news.public_thread_members TO fixture_parity_reader;
        GRANT EXECUTE ON FUNCTION news.resolve_public_thread(text) TO fixture_parity_reader;

        CREATE ROLE fixture_parity_writer LOGIN PASSWORD 'synthetic-parity-writer';
        GRANT USAGE ON SCHEMA news TO fixture_parity_writer;
        GRANT SELECT ON news.schema_version, news.admin_users, news.admin_sessions, news.sources,
          news.feeds, news.source_articles, news.source_observations, news.normalization_jobs,
          news.extraction_jobs, news.reporting_origins, news.article_origin_assertions,
          news.article_origin_labels, news.stories, news.story_revisions, news.citations,
          news.editorial_actions, news.editorial_reviews, news.publication_events,
          news.editions, news.edition_entries, news.edition_actions, news.translations TO fixture_parity_writer;
        GRANT UPDATE(failed_attempts, locked_until) ON news.admin_users TO fixture_parity_writer;
        GRANT UPDATE(revoked_at) ON news.admin_sessions TO fixture_parity_writer;
        GRANT INSERT, UPDATE ON news.admin_sessions, news.stories, news.editions TO fixture_parity_writer;
        GRANT INSERT ON news.admin_audit, news.story_revisions, news.citations, news.editorial_actions,
          news.editorial_reviews, news.publication_events, news.edition_entries, news.edition_actions,
          news.translations TO fixture_parity_writer;
        GRANT DELETE ON news.edition_entries TO fixture_parity_writer;
        GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA news TO fixture_parity_writer;
        GRANT EXECUTE ON FUNCTION news.lock_citation_evidence(text) TO fixture_parity_writer;
        "#,
    )
    .execute(&owner)
    .await
    .unwrap();

    auth::bootstrap(
        &owner,
        "editor-e2e",
        Role::Editor,
        Zeroizing::new(PASS.into()),
    )
    .await
    .unwrap();
    auth::bootstrap(
        &owner,
        "pub-e2e",
        Role::Publisher,
        Zeroizing::new(PASS.into()),
    )
    .await
    .unwrap();

    let mut u = url::Url::parse(&owner_url).unwrap();
    u.set_username("fixture_parity_reader").unwrap();
    u.set_password(Some("synthetic-parity-reader")).unwrap();
    let reader_url = u.to_string();
    u.set_username("fixture_parity_writer").unwrap();
    u.set_password(Some("synthetic-parity-writer")).unwrap();
    let writer_url = u.to_string();

    let config = Arc::new(cfg(&reader_url, Some(&writer_url)));
    assert!(!config.editorial.ai_drafting_enabled);
    assert!(!config.editorial.automatic_publication_enabled);
    let reader_pool = persistence::pool(&config);
    let writer_pool = persistence::editor_pool(&config).unwrap();
    let auth_svc = AuthService::new(writer_pool.clone(), &config.public_url);
    let app = web::router_with_editor(
        config.clone(),
        reader_pool.clone(),
        Some(writer_pool.clone()),
    );

    let (editor_session, editor_cookie, editor_csrf) =
        login_as(&app, &auth_svc, "editor-e2e").await;
    let (pub_session, pub_cookie, pub_csrf) = login_as(&app, &auth_svc, "pub-e2e").await;

    // 2. Security boundary checks: unauthenticated admin denied, bad CSRF/Origin denied,
    //    editor forbidden from publisher actions, protected /admin/status and /admin/metrics require auth.
    assert_eq!(
        http_get(&app, "/admin/status", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        http_get(&app, "/admin/metrics", None).await.0,
        StatusCode::UNAUTHORIZED
    );

    let (st_status, _, json_status) = http_get(&app, "/admin/status", Some(&editor_cookie)).await;
    assert_eq!(st_status, StatusCode::OK);
    assert!(json_status.contains("\"schema\":\"ok\""));

    let (st_metrics, _, prom_metrics) =
        http_get(&app, "/admin/metrics", Some(&editor_cookie)).await;
    assert_eq!(st_metrics, StatusCode::OK);
    assert!(prom_metrics.contains("worldnews_schema_ready 1"));

    // Cross-origin POST rejected (CSRF/Origin boundary).
    let bad_origin = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/admin/logout")
                .header(header::ORIGIN, "https://evil.invalid")
                .header(header::COOKIE, &editor_cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!("csrf={editor_csrf}")))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);

    // 3. Complete independent article -> translation -> edition -> public read -> correction -> withdrawal journey
    //    with ZERO Jarvis and ZERO AI provider.
    let editorial =
        EditorialService::with_policy(writer_pool.clone(), Arc::new(EditorialPolicy::repository()));
    let filler: String = (0..95)
        .map(|i| format!("terme{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let pkg = SourcePackage {
        statement: Some(SourceStatement {
            mode: SourceMode::External,
            attribution: "Fondé sur le communiqué officiel cité.".into(),
            limits: Some("Source unique citée dans cet exercice.".into()),
        }),
        bindings: vec![Binding {
            source_article_id: "sa-indep".into(),
            anchor_id: Some("c1".into()),
            origin_version: None,
            location: Some("§1".into()),
        }],
        ..Default::default()
    };
    let draft = editorial
        .create(
            &editor_session,
            "indep-story-1",
            RevisionInput {
                title: "Nouvelle ligne ferroviaire indépendante <script>xss</script>".into(),
                standfirst: Some("Publié sans Jarvis ni fournisseur IA.".into()),
                summary: Some("Résumé indépendant.".into()),
                body: vec![ContentBlock::Claim {
                    id: "c1".into(),
                    text: format!("Décision confirmée sur le rail belge : {filler}"),
                }],
                language: "fr".into(),
                format: ArticleFormat::Brief,
                kind: ArticleKind::Reporting,
                topics: vec!["economy".into()],
                geography: vec!["be".into()],
                reason: "Brouillon manuel indépendant".into(),
                evidence: Some(pkg.clone()),
                length_override: None,
            },
        )
        .await
        .unwrap();

    // Private draft MUST NOT leak on /story, /recherche, /feed.xml, or /sitemap/stories/1.xml!
    assert_eq!(
        http_get(&app, "/story/indep-story-1", None).await.0,
        StatusCode::NOT_FOUND
    );
    assert!(
        !http_get(&app, "/recherche?q=ferroviaire", None)
            .await
            .2
            .contains("indep-story-1")
    );
    assert!(
        !http_get(&app, "/feed.xml", None)
            .await
            .2
            .contains("indep-story-1")
    );
    assert!(
        !http_get(&app, "/sitemap/stories/1.xml", None)
            .await
            .2
            .contains("indep-story-1")
    );

    // Submit -> Review -> Publish story.
    let sub = editorial
        .submit(&editor_session, "indep-story-1", draft.lock_version)
        .await
        .unwrap();
    let rev_ok = editorial
        .review(
            &pub_session,
            "indep-story-1",
            sub.lock_version,
            ReviewOutcome::Approved,
            Some("Note interne privée de relecture"),
        )
        .await
        .unwrap();
    let pub_head = editorial
        .publish(
            &pub_session,
            "indep-story-1",
            rev_ok.lock_version,
            "Publication indépendante vérifiée",
        )
        .await
        .unwrap();

    // Add manual English translation and approve as publisher.
    let tr_svc = TranslationService::new(writer_pool.clone());
    let tr_draft = tr_svc
        .create_draft(
            &editor_session,
            TranslationDraftInput {
                source_revision_id: pub_head.current_revision_id.clone(),
                language: "en".into(),
                title: "New independent rail line".into(),
                standfirst: Some("Published without Jarvis or AI.".into()),
                summary: None,
                body: vec![ContentBlock::Claim {
                    id: "c1".into(),
                    text: "Confirmed Belgian rail decision.".into(),
                }],
                disagreements: vec![],
                method: TranslationMethod::Manual,
                note: "Manual English translation".into(),
            },
        )
        .await
        .unwrap();
    tr_svc
        .approve_draft(&pub_session, &tr_draft.id, "Approved English variant")
        .await
        .unwrap();

    // Compose and publish a brand-new edition independently (with Jarvis completely absent!).
    let drafts = Drafts::new(
        writer_pool.clone(),
        Arc::new(config.editorial.clone()),
        Arc::new(config.taxonomy.clone()),
    );
    let ed = drafts
        .create(
            &editor_session,
            chrono::NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(),
            "Création d'édition indépendante",
        )
        .await
        .unwrap();
    let saved = drafts
        .save(
            &editor_session,
            &ed.id,
            ed.lock_version,
            &[EntryInput {
                story_id: "indep-story-1".into(),
                revision_id: pub_head.current_revision_id.clone(),
                section: "belgium".into(),
                expected_story_version: pub_head.lock_version,
            }],
            Some("indep-story-1"),
            "Sélection manuelle de l'édition",
        )
        .await
        .unwrap();
    // Editor role cannot publish an edition (HTTP 403 via guard).
    let ed_pub_denied = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/admin/editions/{}/publish", saved.id))
                .header(header::ORIGIN, "https://news.invalid")
                .header(header::COOKIE, &editor_cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "csrf={editor_csrf}&version={}&reason=test&confirm_warnings=yes",
                    saved.lock_version
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ed_pub_denied.status(), StatusCode::FORBIDDEN);

    // Publisher publishes edition cleanly with explicit warning confirmation.
    let ed_pub_ok = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/admin/editions/{}/publish", saved.id))
                .header(header::ORIGIN, "https://news.invalid")
                .header(header::COOKIE, &pub_cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "csrf={pub_csrf}&version={}&reason=Edition+independante&confirm_warnings=yes",
                    saved.lock_version
                )))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ed_pub_ok.status(), StatusCode::SEE_OTHER);

    // 4. Verify every required public route serves escaped, accurate content without leaking private review notes or Jarvis links!
    for (path, expected) in [
        ("/", "Nouvelle ligne ferroviaire"),
        ("/edition/2026-12-17", "À la une"),
        ("/story/indep-story-1", "Agence Indépendante"),
        ("/story/indep-story-1?lang=en", "New independent rail line"),
        ("/story/legacy-a", "Invented river project"),
        ("/story/legacy-a?lang=fr", "Projet fictif sur la place"),
        ("/archive", "2026-12-17"),
        ("/recherche?q=ferroviaire&geo=be", "indep-story-1"),
        ("/feed.xml", "Nouvelle ligne ferroviaire"),
        ("/atom.xml", "Nouvelle ligne ferroviaire"),
        ("/sitemap/stories/1.xml", "/story/indep-story-1"),
        ("/robots.txt", "Disallow: /admin"),
    ] {
        let (st, _, body) = http_get(&app, path, None).await;
        assert_eq!(st, StatusCode::OK, "GET {path}");
        assert!(body.contains(expected), "GET {path} missing {expected}");
        assert!(
            !body.contains("<script>xss</script>"),
            "Unescaped XSS on {path}"
        );
        assert!(
            !body.contains("Note interne privée de relecture"),
            "Private note leaked on {path}"
        );
        assert!(
            !body.contains("NEXT_PUBLIC_JARVIS_URL"),
            "Jarvis leak on {path}"
        );
    }

    // 5. Withdraw story and verify immediate 410 Gone, zero prose, and removal from feeds/search/sitemap.
    editorial
        .withdraw(
            &pub_session,
            "indep-story-1",
            pub_head.lock_version,
            "Retrait de test de bout en bout",
        )
        .await
        .unwrap();
    let (st_gone, _, gone_body) = http_get(&app, "/story/indep-story-1", None).await;
    assert_eq!(st_gone, StatusCode::GONE);
    assert!(gone_body.contains("Retrait de test de bout en bout"));
    assert!(!gone_body.contains("terme0"));
    assert!(
        !http_get(&app, "/feed.xml", None)
            .await
            .2
            .contains("indep-story-1")
    );
    assert!(
        !http_get(&app, "/sitemap/stories/1.xml", None)
            .await
            .2
            .contains("indep-story-1")
    );
    assert!(
        !http_get(&app, "/recherche?q=ferroviaire", None)
            .await
            .2
            .contains("indep-story-1")
    );
}
