use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use http_body_util::BodyExt;
use std::sync::Arc;
use tower::ServiceExt;
use world_news::{config::Config, persistence, web};

fn config(reader: &str) -> Config {
    Config::from_lookup(|key| match key {
        "DATABASE_URL" => Some(reader.into()),
        "PUBLIC_URL" => Some("https://news.invalid".into()),
        _ => None,
    })
    .unwrap()
}

async fn get(app: &Router, uri: &str) -> (StatusCode, axum::http::HeaderMap, String) {
    let resp = app
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
#[ignore = "requires disposable WORLDNEWS_TEST_DATABASE_URL"]
async fn archive_indexed_multilingual_search_and_story_timelines() {
    assert_eq!(
        std::env::var("WORLDNEWS_TEST_ALLOW_RESET").as_deref(),
        Ok("1")
    );
    let owner_url = std::env::var("WORLDNEWS_TEST_DATABASE_URL").unwrap();
    let owner = persistence::pool(&config(&owner_url));
    persistence::migrate(&owner).await.unwrap();

    // Seed multi-year editions, multilingual stories (FR global science, NL Belgian news,
    // ES world news + reviewed FR translation, private draft), cited source, and threads (including merged alias + unknown date).
    sqlx::raw_sql(
        r#"
        INSERT INTO news.sources(id, name, homepage_url) VALUES
          ('src-belga', 'Agence Synthétique', 'https://belga.invalid'),
          ('src-sci', 'Revue Astronomie', 'https://sci.invalid');
        INSERT INTO news.source_articles(id, source_id, canonical_key, original_url, title, language) VALUES
          ('sa-1', 'src-belga', 'https://belga.invalid/1', 'https://belga.invalid/1', 'Spoorwegoverleg in Antwerpen', 'nl'),
          ('sa-2', 'src-sci', 'https://sci.invalid/2', 'https://sci.invalid/2', 'Exoplanète observée', 'fr');

        -- Stories:
        -- 1. French global science (language=fr, topics={science}, geo={world})
        INSERT INTO news.stories(id, state, review_state, lock_version) VALUES
          ('st-fr-sci', 'draft', 'draft', 1),
          ('st-nl-be', 'draft', 'draft', 1),
          ('st-es-world', 'draft', 'draft', 1),
          ('st-private', 'draft', 'draft', 1);

        INSERT INTO news.story_revisions(id, story_id, number, title, standfirst, body, language, format, kind, topics, geography, actor_id) VALUES
          ('rev-fr-sci', 'st-fr-sci', 1, 'Télescope spatial : nouvelle exoplanète <script>x</script>', 'Découverte astronomique internationale.',
           '[{"type":"paragraph","text":"Les astrophysiciens confirment une orbite tempérée hors du système solaire."}]',
           'fr', 'standard', 'reporting', ARRAY['science'], ARRAY['world'], 'seed'),
          ('rev-nl-be', 'st-nl-be', 1, 'Nieuw spoorwegakkoord in Antwerpen', 'Belgisch mobiliteitsplan voor 2026.',
           '[{"type":"paragraph","text":"De federale regering en het Vlaamse gewest investeren in het spoor."}]',
           'nl', 'brief', 'reporting', ARRAY['economy'], ARRAY['be'], 'seed'),
          ('rev-es-world', 'st-es-world', 1, 'Cumbre climática en Madrid', 'Acuerdo global sobre emisiones.',
           '[{"type":"paragraph","text":"Los delegados acuerdan objetivos de reducción de carbono."}]',
           'es', 'analysis', 'analysis', ARRAY['environment'], ARRAY['world'], 'seed'),
          ('rev-private', 'st-private', 1, 'SECRET-DRAFT-NEVER-VISIBLE exoplanète', 'Private draft note.',
           '[{"type":"paragraph","text":"SECRET-DRAFT-NEVER-VISIBLE"}]',
           'fr', 'brief', 'reporting', ARRAY['science'], ARRAY['world'], 'seed');

        INSERT INTO news.citations(revision_id, claim_id, source_article_id) VALUES
          ('rev-nl-be', 'c-nl', 'sa-1'),
          ('rev-fr-sci', 'c-sci', 'sa-2');

        INSERT INTO news.publication_events(story_id, revision_id, action, public_reason, actor_id) VALUES
          ('st-fr-sci', 'rev-fr-sci', 'published', 'Publication initiale', 'seed'),
          ('st-nl-be', 'rev-nl-be', 'published', 'Publication initiale', 'seed'),
          ('st-es-world', 'rev-es-world', 'published', 'Publication initiale', 'seed');

        UPDATE news.stories SET state='published', review_state='approved', current_revision_id='rev-fr-sci', published_revision_id='rev-fr-sci' WHERE id='st-fr-sci';
        UPDATE news.stories SET state='published', review_state='approved', current_revision_id='rev-nl-be', published_revision_id='rev-nl-be' WHERE id='st-nl-be';
        UPDATE news.stories SET state='published', review_state='approved', current_revision_id='rev-es-world', published_revision_id='rev-es-world' WHERE id='st-es-world';
        UPDATE news.stories SET current_revision_id='rev-private' WHERE id='st-private';

        -- Add a reviewed French translation for the Spanish world story.
        INSERT INTO news.translations(source_revision_id, language, number, title, body, method, review_state, actor_id) VALUES
          ('rev-es-world', 'fr', 1, 'Sommet climatique à Madrid', '[{"type":"paragraph","text":"Les délégués adoptent un accord sur la décarbonation."}]', 'manual', 'reviewed', 'seed');

        -- Add a correction on st-nl-be so timeline distinguishes corrected developments.
        INSERT INTO news.story_revisions(id, story_id, number, title, standfirst, body, language, format, kind, topics, geography, actor_id) VALUES
          ('rev-nl-be-2', 'st-nl-be', 2, 'Nieuw spoorwegakkoord in Antwerpen (bijgewerkt)', 'Belgisch mobiliteitsplan voor 2026.',
           '[{"type":"paragraph","text":"De federale regering en het Vlaamse gewest investeren in het spoor."}]',
           'nl', 'brief', 'reporting', ARRAY['economy'], ARRAY['be'], 'seed');
        INSERT INTO news.publication_events(story_id, revision_id, action, public_reason, actor_id) VALUES
          ('st-nl-be', 'rev-nl-be-2', 'corrected', 'Précision budgétaire', 'seed');
        UPDATE news.stories SET current_revision_id='rev-nl-be-2', published_revision_id='rev-nl-be-2' WHERE id='st-nl-be';

        -- Multi-year editions (2025-12-31, 2026-01-02, 2026-03-29 DST boundary).
        INSERT INTO news.editions(id, edition_date, publication_timezone) VALUES
          ('ed-2025-12-31', '2025-12-31', 'Europe/Brussels'),
          ('ed-2026-01-02', '2026-01-02', 'Europe/Brussels'),
          ('ed-2026-03-29', '2026-03-29', 'Europe/Brussels');
        INSERT INTO news.edition_entries(edition_id, story_id, revision_id, section, position, is_lead) VALUES
          ('ed-2025-12-31', 'st-es-world', 'rev-es-world', 'international', 0, true),
          ('ed-2026-01-02', 'st-fr-sci', 'rev-fr-sci', 'science-tech-economy', 0, true),
          ('ed-2026-03-29', 'st-nl-be', 'rev-nl-be-2', 'belgium', 0, true);
        UPDATE news.editions SET state='published', published_at=now() WHERE id IN ('ed-2025-12-31','ed-2026-01-02','ed-2026-03-29');

        -- Curated threads: canonical thread + merged alias thread; one member with known date, one with NULL unknown date.
        INSERT INTO news.threads(id, title, state, lock_version) VALUES
          ('th-rail', 'Réseau ferroviaire et climat européen', 'active', 1),
          ('th-old-alias', 'Ancien fil fusionné', 'closed', 1);
        UPDATE news.threads SET merged_into='th-rail' WHERE id='th-old-alias';
        INSERT INTO news.thread_stories(thread_id, story_id, update_at) VALUES
          ('th-rail', 'st-nl-be', '2026-03-29T10:00:00Z'),
          ('th-rail', 'st-es-world', NULL);

        CREATE ROLE fixture_disc_reader LOGIN PASSWORD 'synthetic-disc-reader';
        GRANT USAGE ON SCHEMA news TO fixture_disc_reader;
        GRANT SELECT ON news.schema_version, news.public_stories, news.public_revisions,
          news.public_editions, news.public_edition_entries, news.public_citations,
          news.public_notices, news.public_translations, news.public_thread_heads,
          news.public_thread_members TO fixture_disc_reader;
        GRANT EXECUTE ON FUNCTION news.resolve_public_thread(text) TO fixture_disc_reader;
        "#,
    )
    .execute(&owner)
    .await
    .unwrap();

    let mut url = url::Url::parse(&owner_url).unwrap();
    url.set_username("fixture_disc_reader").unwrap();
    url.set_password(Some("synthetic-disc-reader")).unwrap();
    let cfg = Arc::new(config(url.as_str()));
    let reader_pool = persistence::pool(&cfg);
    let app = web::router(cfg, reader_pool.clone());

    // 1. Archive (#37): month/year grouping, year & DST boundaries, section & date filters.
    let (st, _, archive_html) = get(&app, "/archive").await;
    assert_eq!(st, StatusCode::OK);
    assert!(archive_html.contains("Mars 2026"));
    assert!(archive_html.contains("Janvier 2026"));
    assert!(archive_html.contains("Décembre 2025"));
    assert!(archive_html.contains("/edition/2026-03-29"));
    assert!(archive_html.contains("/edition/2025-12-31"));

    let (st, _, sec_html) = get(&app, "/archive?section=belgium").await;
    assert_eq!(st, StatusCode::OK);
    assert!(sec_html.contains("/edition/2026-03-29"));
    assert!(!sec_html.contains("/edition/2025-12-31"));

    let (st, _, range_html) = get(&app, "/archive?from=2026-01-01&to=2026-01-31").await;
    assert_eq!(st, StatusCode::OK);
    assert!(range_html.contains("/edition/2026-01-02"));
    assert!(!range_html.contains("/edition/2026-03-29"));
    assert_eq!(
        get(&app, "/archive?from=2026-05-01&to=2026-01-01").await.0,
        StatusCode::BAD_REQUEST
    );

    // 2. Indexed multilingual search (#38 + #24): French global science, Dutch Belgian, Spanish via FR translation,
    //    source filter, malformed query resilience, XSS escaping, and zero draft leakage!
    let (st, _, fr_search) =
        get(&app, "/recherche?q=exoplan%C3%A8te&topic=science&geo=world").await;
    assert_eq!(st, StatusCode::OK);
    assert!(fr_search.contains("Télescope spatial"));
    assert!(fr_search.contains("&#60;script&#62;"));
    assert!(!fr_search.contains("<script>"));
    assert!(!fr_search.contains("SECRET-DRAFT-NEVER-VISIBLE"));

    let (st, _, nl_search) = get(&app, "/recherche?q=spoorwegakkoord&lang=nl&geo=be").await;
    assert_eq!(st, StatusCode::OK);
    assert!(nl_search.contains("Antwerpen"));
    assert!(!nl_search.contains("Télescope"));

    // Searching in French finds the Spanish story via its reviewed French translation WITHOUT duplicate spam.
    let (st, _, tr_search) = get(&app, "/recherche?q=d%C3%A9carbonation&lang=fr").await;
    assert_eq!(st, StatusCode::OK);
    assert!(tr_search.contains("Cumbre climática en Madrid"));
    assert!(tr_search.contains("Sommet climatique à Madrid"));
    assert!(tr_search.contains("/story/st-es-world?lang=fr"));

    // Source filter works via public_citations.
    let (st, _, src_search) = get(&app, "/recherche?source=src-sci").await;
    assert_eq!(st, StatusCode::OK);
    assert!(src_search.contains("Télescope spatial"));
    assert!(!src_search.contains("Antwerpen"));

    // Malformed punctuation query does not error; >200 char query returns 400.
    let (st, _, _) = get(&app, "/recherche?q=(((+%22unclosed+%26%26").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        get(&app, &format!("/recherche?q={}", "a".repeat(201)))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );

    // Verify EXPLAIN ANALYZE executes cleanly over the GIN-indexed search_vector columns.
    let plan: Vec<String> = sqlx::query_scalar(
        "EXPLAIN (ANALYZE, FORMAT TEXT) \
         SELECT id FROM news.public_stories \
         WHERE search_vector @@ websearch_to_tsquery('pg_catalog.french', 'exoplanète')",
    )
    .fetch_all(&reader_pool)
    .await
    .unwrap();
    assert!(!plan.is_empty());

    // 3. Developing-story timelines & deduplicated /sujets (#39):
    let (st, _, sujets_html) = get(&app, "/sujets").await;
    assert_eq!(st, StatusCode::OK);
    assert!(sujets_html.contains("Réseau ferroviaire et climat européen"));
    assert!(sujets_html.contains("2 article(s)"));
    assert!(!sujets_html.contains("Ancien fil fusionné"));

    // Merged alias thread redirects cleanly (301) to canonical /sujets/th-rail.
    let (st, headers, _) = get(&app, "/sujets/th-old-alias").await;
    assert_eq!(st, StatusCode::MOVED_PERMANENTLY);
    assert_eq!(headers[header::LOCATION], "/sujets/th-rail");

    // Canonical thread timeline distinguishes corrected development vs new development and shows unknown dates honestly.
    let (st, _, thread_html) = get(&app, "/sujets/th-rail").await;
    assert_eq!(st, StatusCode::OK);
    assert!(thread_html.contains("Développement corrigé"));
    assert!(thread_html.contains("Nouveau développement"));
    assert!(thread_html.contains("Date de développement inconnue"));
    assert!(thread_html.contains("/edition/2026-03-29"));
    assert!(thread_html.contains("/edition/2025-12-31"));

    // 4. Syndication feeds, sitemaps, robots.txt, JSON-LD, reader.js and print sizing (#40-#43):
    let (st, hdrs, rss) = get(&app, "/feed.xml").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        hdrs[header::CONTENT_TYPE],
        "application/rss+xml; charset=utf-8"
    );
    assert!(rss.contains("&lt;script&gt;x&lt;/script&gt;"));
    assert!(!rss.contains("<script>"));
    assert!(!rss.contains("SECRET-DRAFT-NEVER-VISIBLE"));
    assert!(rss.contains("Revue Astronomie"));

    let (st, hdrs, atom) = get(&app, "/atom.xml").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        hdrs[header::CONTENT_TYPE],
        "application/atom+xml; charset=utf-8"
    );
    assert!(atom.contains("<feed xmlns=\"http://www.w3.org/2005/Atom\""));
    assert!(!atom.contains("SECRET-DRAFT-NEVER-VISIBLE"));

    let (st, _, sm_idx) = get(&app, "/sitemap.xml").await;
    assert_eq!(st, StatusCode::OK);
    assert!(sm_idx.contains("https://news.invalid/sitemap/editions/1.xml"));
    assert!(sm_idx.contains("https://news.invalid/sitemap/stories/1.xml"));

    let (st, _, sm_ed) = get(&app, "/sitemap/editions/1.xml").await;
    assert_eq!(st, StatusCode::OK);
    assert!(sm_ed.contains("https://news.invalid/edition/2026-03-29"));

    let (st, _, sm_st) = get(&app, "/sitemap/stories/1.xml").await;
    assert_eq!(st, StatusCode::OK);
    assert!(sm_st.contains("https://news.invalid/story/st-fr-sci"));
    assert!(!sm_st.contains("st-private"));

    let (st, _, robots) = get(&app, "/robots.txt").await;
    assert_eq!(st, StatusCode::OK);
    assert!(robots.contains("Disallow: /admin"));
    assert!(robots.contains("Disallow: /recherche"));
    assert!(robots.contains("Sitemap: https://news.invalid/sitemap.xml"));

    // Story page emits accurate JSON-LD (AnalysisNewsArticle for analysis) and respects ?print=letter.
    let (st, _, story_html) = get(&app, "/story/st-es-world?print=letter").await;
    assert_eq!(st, StatusCode::OK);
    assert!(story_html.contains("data-print-size=\"letter\""));
    assert!(story_html.contains("\"@type\":\"AnalysisNewsArticle\""));
    assert!(story_html.contains("/assets/reader.js"));

    let (st, hdrs, js) = get(&app, "/assets/reader.js").await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        hdrs[header::CONTENT_TYPE],
        "application/javascript; charset=utf-8"
    );
    assert!(js.contains("worldnews.reader.v1"));
}
