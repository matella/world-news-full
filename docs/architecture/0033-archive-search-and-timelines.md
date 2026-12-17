# ADR 0033: Indexed multilingual search, month/year archive and public story timelines

- **Status:** Accepted
- **Date:** 2026-12-17
- **Related issues:** #37 (W04), #38 (W05), #39 (W06), #24 (I07)

## Context

Public readers need bounded archive browsing over historical editions, fast multilingual
full-text search consuming the shared taxonomy without a separate search cluster, and public
timelines over curated story threads without exposing drafts or fabricating dates.

## Decision

1. **Migration 22 (`22_indexed_multilingual_search.sql`)**:
   - Adds pure `IMMUTABLE` helpers `news.search_regconfig(lang)` (mapping `fr`, `en`, `nl`,
     `de`, `es`, `it`, `pt` to explicit Postgres dictionaries with `pg_catalog.simple`
     fallback) and `news.extract_body_plain_text(body)`.
   - Adds stored generated `search_vector` columns and `GIN` indexes on `news.story_revisions`
     (plus `topics` and `geography` GIN indexes) and `news.translations`.
   - Appends `search_vector` to `news.public_revisions`, `news.public_stories`, and
     `news.public_translations` without altering existing columns or reader grants.
2. **Stable archive (`src/repository.rs`, `src/web/reader_views.rs`, `templates/archive.html`)**:
   - Keyset-paginated (`before_date`, `before_id`, page size 20) over `news.public_editions`
     with optional `from`/`to` date range and taxonomy `section` filters, grouped by French
     month/year in the explicit publication timezone without fabricating missing calendar dates.
3. **Indexed multilingual search (`src/search.rs`, `templates/search.html`)**:
   - Queries only restricted public views using `websearch_to_tsquery` (resilient to malformed
     punctuation), deduplicating per story while surfacing translation matches distinctly.
   - Consumes the shared `Taxonomy` for `topic` and `geo` filters (completing #24) plus
     `lang`, `from`/`to` edition dates, and cited `source` filters with bounded offsets.
   - Generates plain-text snippets in Rust auto-escaped by Askama (never raw HTML `ts_headline`).
4. **Developing-story timelines (`/sujets`, `/sujets/{id}`, `/thread/{id}`)**:
   - Consumes `Threads::heads` and `Threads::timeline` over `public_thread_heads`,
     `public_thread_members`, and `resolve_public_thread`.
   - Redirects merged thread aliases (`301 Moved Permanently`) to the canonical thread,
     batches edition links and public correction notices to distinguish new developments,
     corrected developments, and unchanged republications, and displays unknown update
     timestamps honestly without inventing dates.

## Compatibility and rollback

Schema 22 requires a matching schema-22 binary. Existing public view columns and grants are
preserved. No separate search cluster or live migration is introduced.
