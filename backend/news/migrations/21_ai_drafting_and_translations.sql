-- Optional AI drafting jobs (disabled by default, draft-only, budgeted)
-- and explicit revision-aware translation metadata/views (#32, #33).

CREATE TABLE news.ai_draft_jobs (
    id text PRIMARY KEY DEFAULT gen_random_uuid()::text CHECK (length(id) BETWEEN 1 AND 200),
    story_id text REFERENCES news.stories(id),
    created_revision_id text REFERENCES news.story_revisions(id),
    provider text NOT NULL CHECK (length(btrim(provider)) BETWEEN 1 AND 100),
    model text CHECK (model IS NULL OR length(btrim(model)) BETWEEN 1 AND 120),
    data_sharing_mode text NOT NULL CHECK (data_sharing_mode IN ('metadata_only','licensed_and_original_only')),
    source_article_ids text[] NOT NULL CHECK (cardinality(source_article_ids) BETWEEN 1 AND 50),
    input_hash text NOT NULL CHECK (input_hash ~ '^[0-9a-f]{64}$'),
    state text NOT NULL DEFAULT 'queued' CHECK (state IN ('queued','running','completed','partial','failed','cancelled')),
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts integer NOT NULL DEFAULT 3 CHECK (max_attempts BETWEEN 1 AND 10),
    estimated_cost_cents integer NOT NULL DEFAULT 0 CHECK (estimated_cost_cents >= 0),
    actual_cost_cents integer NOT NULL DEFAULT 0 CHECK (actual_cost_cents >= 0),
    error_code text,
    warnings jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(warnings) = 'array'),
    requested_by text NOT NULL CHECK (length(btrim(requested_by)) > 0),
    cancelled_by text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    completed_at timestamptz,
    CHECK (attempts <= max_attempts),
    CHECK (state <> 'cancelled' OR cancelled_by IS NOT NULL),
    CHECK (story_id IS NULL OR created_revision_id IS NOT NULL)
);
CREATE INDEX ai_draft_jobs_daily_usage ON news.ai_draft_jobs(created_at DESC, id);
CREATE INDEX ai_draft_jobs_state_created ON news.ai_draft_jobs(state, created_at DESC, id);

CREATE TRIGGER immutable_ai_draft_job_delete BEFORE DELETE ON news.ai_draft_jobs
    FOR EACH ROW EXECUTE FUNCTION news.reject_immutable_change();

-- Extend immutable translations with optional standfirst, summary and private provenance.
ALTER TABLE news.translations
    ADD COLUMN standfirst text,
    ADD COLUMN summary text,
    ADD COLUMN provenance jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(provenance) = 'object');

CREATE INDEX translations_source_lang_num ON news.translations(source_revision_id, language, number DESC);

-- Append standfirst, summary and story_id to public_translations while preserving column order
-- and existing grants. Includes reviewed/legacy translations of previously published revisions
-- of still-published stories so stale translations are detected accurately after corrections.
CREATE OR REPLACE VIEW news.public_translations WITH (security_barrier=true) AS
SELECT t.id, t.source_revision_id, t.language, t.number, t.title, t.body, t.disagreements,
       t.method, t.review_state, t.created_at, t.standfirst, t.summary, r.story_id
FROM news.translations t
JOIN news.story_revisions r ON r.id = t.source_revision_id
JOIN news.stories s ON s.id = r.story_id
WHERE s.state = 'published'
  AND t.review_state IN ('reviewed', 'legacy_unverified')
  AND (
      r.id = s.published_revision_id
      OR EXISTS (
          SELECT 1 FROM news.publication_events pe
          WHERE pe.story_id = s.id AND pe.revision_id = r.id
            AND pe.action IN ('published', 'corrected', 'imported')
      )
  );
