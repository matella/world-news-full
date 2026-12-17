# ADR 0032: Optional AI drafting adapter and revision-aware translations

- **Status:** Accepted
- **Date:** 2026-12-17
- **Related issues:** #32 (E07), #33 (E08)

## Context

World News must remain fully operable without any AI provider or external credentials. At the
same time, the roadmap requires:
1. An optional, disabled-by-default drafting adapter boundary (#32) that enforces explicit
   data-sharing rules, cost/request/time budgets, untrusted-input handling, structured output
   validation, citation grounding, cancellation/retry, and draft-only persistence.
2. Revision-aware translation management (#33) so readers see explicit original/translation
   provenance, stale translations are never mixed with corrected revisions, and editors can
   manually translate and review articles without AI.

## Decision

1. **Migration 21 (`21_ai_drafting_and_translations.sql`)**:
   - Adds private table `news.ai_draft_jobs` with delete-protection trigger, daily usage index,
     explicit `data_sharing_mode`, attempt/cost bounds, and `cancelled_by` audit.
   - Extends immutable `news.translations` with optional `standfirst`, `summary`, and private
     `provenance` JSON, and appends `standfirst`/`summary` to `news.public_translations`
     without altering existing columns or reader grants.
2. **Optional AI drafting (`src/ai.rs`, `src/domain.rs`)**:
   - `config/editorial.json` keeps `ai_drafting_enabled: false` and `automatic_publication_enabled: false`.
   - Enabling `ai_drafting_enabled` requires an explicit `ai_drafting` block (provider, non-disabled
     `data_sharing_mode`, daily request/cost limits, byte limits, timeout, and `credential_env`
     for non-local providers).
   - `AiDraftingService` strictly respects source `usage_policy` (`metadata_only` text never
     leaves the host), frames source payloads as untrusted data, rejects unknown JSON keys,
     oversized/malformed output, and any citation referencing an unprovided source or nonexistent
     claim ID.
   - Valid suggestions are saved solely as private `draft` stories (`kind = 'automated_summary'`,
     `review_state = 'draft'`, `provenance.verified = false`, `requires_human_review = true`).
3. **Revision-aware translations (`src/translations.rs`, `src/repository.rs`, `src/web/admin/translations.rs`)**:
   - Every translation is immutably bound to one `source_revision_id`. Claim IDs in translated
     bodies must be a subset of the source revision's claim IDs.
   - Manual translation drafts (`Permission::Edit`) remain private until a publisher approves
     them (`Permission::Publish`), appending an immutable `reviewed` version.
   - Public story snapshots resolve `?lang=` inside the same `REPEATABLE READ` transaction as
     revisions, notices, and citations. Translations from superseded revisions are marked stale
     and never mixed with the current revision's prose or citations; unsupported or unavailable
     locales fall back honestly to the original language with explicit notices and JS-free links.

## Compatibility and rollback

Schema 21 requires a matching schema-21 binary (`schema_version` check). No existing public
view columns, reader grants, or historical archive rows are removed or rewritten. Rollback to a
schema-20 binary requires restoring a pre-migration backup; no live migration is authorised by
source integration.
