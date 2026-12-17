# Performance targets, bounds and caching strategy (#45)

Performance bounds are verified locally against a repeatable synthetic Postgres 18 corpus
(`python3 scripts/benchmark_rust.py`). No production host is ever benchmarked.

## Resource and query bounds

- **Connection pools (`src/persistence.rs`)**: bounded `PgPool` (`max_connections = 5` reader,
  `max_connections = 3` editor, `acquire_timeout = 3s`, `idle_timeout = 30s`), per-session
  `statement_timeout = 5000ms` and `lock_timeout = 3000ms`.
- **Pagination & result caps**: all public and private lists use bounded keyset/offset windows
  (20 editions/archive/threads/search results per page, max 200 entries per edition, max 50 feed
  items, max 500 URLs per sitemap shard, max 1000 search offset).
- **N+1 prevention**: edition snapshots batch citation counts and available languages in two
  `ANY($1)` queries; thread timelines batch edition appearances and correction notices in two
  `ANY($1)` queries; feeds batch source attributions in one `ANY($1)` query.
- **Indexes**: `editions_published_tz_date`, `edition_entries_story`, `publication_events_story_id_desc`,
  `stories_published_id`, `translations_source_lang_num`, `story_revisions_search_gin`,
  `story_revisions_topics_gin`, `story_revisions_geography_gin`, and `translations_search_gin`.
- **Revision-aware HTTP caching (`src/web.rs`)**: public `200 OK` `GET`/`HEAD` responses compute
  a content-hashed weak `ETag` (`W/"<sha256-16>"`) with `Cache-Control: public, max-age=0, must-revalidate`
  (and `max-age=3600` for `/assets/reader.{css,js}`). Because the tag hashes the rendered output,
  any revision update, correction notice, withdrawal (`410 Gone`), translation change, theme
  switch, or print-size parameter invalidates the ETag immediately. `/admin/*` and `/health/*`
  always stay `Cache-Control: no-store`.

## Agreed initial latency targets (synthetic 60-edition / 300-story corpus)

- Single-reader p95 latency: `< 150 ms` across all public routes (`/`, `/edition/{date}`,
  `/story/{id}`, `/archive`, `/recherche`, `/sujets`, `/sujets/{id}`, `/feed.xml`).
- 16 concurrent readers p95 latency: `< 300 ms` with zero 5xx errors and bounded 5-connection
  reader pool.
- See `docs/evidence/performance.md` for measured results and caveats.
