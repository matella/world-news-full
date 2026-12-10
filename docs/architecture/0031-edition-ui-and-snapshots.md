# ADR 0031: native edition composition UI, transactional publication and snapshot overlays

Status: accepted and implemented. Related: #30, #31; extends ADR 0028, ADR 0029 and ADR 0030.

## Decision

Complete edition composition (#30) and transactional snapshot publication (#31) in the
Rust web application without adding new dependencies, client-side JavaScript, automatic
article publication, or external provider calls:

1. **Protected edition composition UI (`/admin/editions`, `/admin/editions/{id}`):**
   - Uses `Drafts` on the editor pool with live session/role checks, CSRF/Origin guards,
     strict form encoding and live `AuthService::reauthorise` on validation/conflict recovery.
   - Editors can filter (`drafts` / `all`), page 20 cards, create drafts for the configured
     publication timezone, add published stories from bounded 20-item choice pages, reorder
     rows (`up`/`down`), remove rows, choose configured taxonomy sections and one explicit
     lead story, explicitly refresh individual stale story fences without automatic updates,
     preview nonpersistently (`Drafts::prepare`), and save versioned drafts (`Drafts::save`).
   - Read-only inspection of stored/legacy editions (`Drafts::get` / `Preview::observe`)
     preserves retired or legacy section labels as `WarningKind::UnknownSection` warnings
     rather than failing the read, while writes remain strictly bounded to configured taxonomy.

2. **Publisher-only transactional snapshot publication (`Drafts::publish`, `POST /admin/editions/{id}/publish`):**
   - Requires live `Permission::Publish`, `SET LOCAL lock_timeout='1s'`, edition `FOR UPDATE`,
     and stable-order `FOR SHARE` locks on every member story.
   - Rejects empty editions, duplicate story/revision selections, missing/ambiguous leads,
     timezone drift, stale story versions, and non-published/withdrawn member stories.
   - Composition warnings (partial edition, missing required sections, reading-time/story-count
     targets, concentration, stale/unknown publication timestamps, approximate reading counts)
     require explicit publisher confirmation (`confirm_warnings=yes`) rather than silent override.
   - Atomically transitions `news.editions.state` to `'published'`, sets `published_at=now()`,
     increments `lock_version`, and records an immutable `action='published'` row in
     `news.edition_actions`. Database triggers (`immutable_edition`, `immutable_edition_entry`)
     and `UNIQUE (edition_date, publication_timezone)` prevent modification or duplicate
     publication for the same edition identity.

3. **Public edition snapshots and transparent correction/withdrawal overlays:**
   - `/` and `/edition/{date}` read a single `REPEATABLE READ READ ONLY` snapshot using only
     existing restricted public views (`public_editions`, `public_edition_entries`,
     `public_revisions`, `public_stories`, `public_notices`).
   - Preserves explicit editorial order, lead marker (`À la une`), content-driven format/nature
     labels, whole-edition reading estimate (or explicit approximate limitation), and honest
     date labelling on `/` when the latest published edition predates today.
   - Historical edition entries link to `/story/{id}?revision={revision_id}`. When a story is
     subsequently corrected, the edition keeps its frozen revision link and displays an
     explicit correction overlay linking to the current version (`/story/{id}`). When a story
     is withdrawn, the edition keeps the slot as `Article retiré` with the public withdrawal
     reason and a link to `/story/{id}` (`410 Gone` + notices, zero withdrawn prose).

4. **Lawful removal requests and retention exceptions:**
   - Standard editorial withdrawal removes public prose immediately (`410 Gone`) while keeping
     the public notice and archive slot.
   - Source storage revocation (`MetadataOnly`) purges stored `news.intake_text` and clears
     `source_articles.body`, keeping metadata/attribution and recording `intake_text_removals`.
   - The application does **not** claim all content can be retained forever: where a valid
     legal/court/erasure order requires hard removal beyond public withdrawal (for example,
     personal data or unlawful material in private revisions, notices or backups), an
     authorised database operator must execute a documented, audited, break-glass redaction
     against the primary database and document the backup retention window until expired
     backups age out. Never fabricate replacement prose or silently rewrite unrelated history.

5. **Schema hardening (Migration 20):**
   - Prevents silent unpublication or deletion of published/withdrawn stories, enforces
     `pg_temp` in `search_path` on `SECURITY DEFINER` functions, blocks publishing editions
     containing withdrawn stories, tightens `terms_url` and citation capture, adds `BEFORE DELETE`
     guards on identity/fetch-history tables, and adds missing read/keyset indexes.

## Consequences and verification

- Schema 20 requires a matching binary (`schema_available` verifies all 20 migrations);
  rollback requires a schema-20-compatible binary or a separately rehearsed restore plan.
- Verified with Rust unit tests, `cargo clippy --all-targets -- -D warnings`, all 21+
  disposable Postgres suites (`scripts/test_database.py`), runtime smoke test, foundation/
  secret/deployment policy checks, and transitional frontend checks. No live migration,
  deployment, or data mutation occurred.
