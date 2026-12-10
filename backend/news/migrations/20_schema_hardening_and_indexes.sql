-- Schema hardening: prevent silent unpublication, fix SECURITY DEFINER search_path,
-- block publishing editions containing withdrawn stories, enforce terms_url/purge,
-- protect identity/audit rows from DELETE, tighten citation capture, and add indexes.

-- 1. Prevent silent unpublication or deletion of published/withdrawn stories.
CREATE OR REPLACE FUNCTION news.require_publication_event() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    latest_action text;
    latest_revision text;
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.state IN ('published','withdrawn') THEN
            RAISE EXCEPTION 'published or withdrawn story cannot be deleted' USING ERRCODE = '23514';
        END IF;
        RETURN OLD;
    END IF;
    IF TG_OP = 'UPDATE' AND OLD.state IN ('published','withdrawn') THEN
        IF NEW.state NOT IN ('published','withdrawn') OR NEW.published_revision_id IS NULL THEN
            RAISE EXCEPTION 'published or withdrawn story cannot revert to private state' USING ERRCODE = '23514';
        END IF;
    END IF;
    IF NEW.state IN ('published','withdrawn') THEN
        SELECT action,revision_id INTO latest_action,latest_revision FROM news.publication_events
            WHERE story_id=NEW.id ORDER BY id DESC LIMIT 1;
        IF latest_revision IS DISTINCT FROM NEW.published_revision_id
            OR (NEW.state='published' AND latest_action NOT IN ('published','corrected','imported'))
            OR (NEW.state='withdrawn' AND latest_action IS DISTINCT FROM 'withdrawn') THEN
            RAISE EXCEPTION 'publication requires a matching audit event' USING ERRCODE = '23514';
        END IF;
    END IF;
    RETURN NEW;
END $$;
DROP TRIGGER publication_has_event ON news.stories;
CREATE TRIGGER publication_has_event BEFORE INSERT OR UPDATE OR DELETE ON news.stories
    FOR EACH ROW EXECUTE FUNCTION news.require_publication_event();

-- 2. Include pg_temp in search_path on SECURITY DEFINER and projection functions.
ALTER FUNCTION news.resolve_public_thread(text) SET search_path = pg_catalog, news, pg_temp;
ALTER FUNCTION news.lock_reporting_origins_for_evidence(text[]) SET search_path = pg_catalog, news, pg_temp;
ALTER FUNCTION news.lock_citation_evidence(text) SET search_path = pg_catalog, news, pg_temp;
ALTER FUNCTION news.project_sourcing(jsonb) SET search_path = pg_catalog, pg_temp;
ALTER FUNCTION news.project_length_assessment(jsonb) SET search_path = pg_catalog, pg_temp;

-- 3. Reject publishing an edition containing a currently withdrawn/private story
--    (while preserving historical imported editions).
CREATE OR REPLACE FUNCTION news.protect_edition() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'INSERT' AND OLD.state='published' THEN
        RAISE EXCEPTION 'published edition is immutable' USING ERRCODE = '23514';
    END IF;
    IF TG_OP <> 'DELETE' AND NEW.state='published' THEN
        IF NOT EXISTS (SELECT 1 FROM news.edition_entries WHERE edition_id=NEW.id) OR EXISTS (
            SELECT 1 FROM news.edition_entries entry
            JOIN news.stories s ON s.id=entry.story_id
            WHERE entry.edition_id=NEW.id AND (
                NOT EXISTS (
                    SELECT 1 FROM news.publication_events event WHERE event.story_id=entry.story_id
                    AND event.revision_id=entry.revision_id AND event.action IN ('published','corrected','imported')
                )
                OR (
                    s.state <> 'published' AND NOT EXISTS (
                        SELECT 1 FROM news.publication_events event WHERE event.story_id=entry.story_id
                        AND event.revision_id=entry.revision_id AND event.action='imported'
                    )
                )
            )
        ) THEN
            RAISE EXCEPTION 'edition requires previously published revisions' USING ERRCODE = '23514';
        END IF;
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;

-- 4. Enforce HTTP(S) terms_url and clear source_articles.body/usage_policy on revocation.
ALTER TABLE news.sources ADD CONSTRAINT sources_terms_url_http
    CHECK (terms_url IS NULL OR terms_url ~ '^https?://');

CREATE OR REPLACE FUNCTION news.purge_disallowed_intake_text() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,news,pg_temp AS $$
BEGIN
    IF NEW.rights_status='unknown' OR NEW.usage_policy='metadata_only'
        OR NEW.rights_note IS NULL OR length(btrim(NEW.rights_note))=0
        OR (NEW.rights_status='documented' AND (NEW.usage_policy<>'licensed_text' OR NEW.terms_url IS NULL OR NEW.terms_url !~ '^https?://'))
        OR (NEW.rights_status='original' AND NEW.usage_policy<>'original') THEN
        WITH removed AS (
            DELETE FROM news.intake_text t USING news.intake_snapshots i,news.source_articles a
            WHERE t.snapshot_id=i.id AND i.source_article_id=a.id AND a.source_id=NEW.id
            RETURNING t.snapshot_id
        )
        INSERT INTO news.intake_text_removals(snapshot_id,source_id,source_version,reason)
            SELECT snapshot_id,NEW.id,NEW.lock_version,'source_storage_policy_revoked' FROM removed;
        UPDATE news.source_articles SET extraction_state='metadata_only',body=NULL,usage_policy='metadata_only'
            WHERE source_id=NEW.id AND (current_intake_id IS NOT NULL OR body IS NOT NULL OR usage_policy<>'metadata_only');
    END IF;
    RETURN NEW;
END $$;

-- 5. Protect finished fetch attempts and identity tables from DELETE.
CREATE OR REPLACE FUNCTION news.protect_finished_fetch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='DELETE' THEN
        RAISE EXCEPTION 'fetch history is immutable' USING ERRCODE='23514';
    END IF;
    IF OLD.outcome<>'started' OR (OLD.id,OLD.feed_id,OLD.source_id,OLD.feed_version,OLD.source_version,OLD.started_at)
        IS DISTINCT FROM (NEW.id,NEW.feed_id,NEW.source_id,NEW.feed_version,NEW.source_version,NEW.started_at) THEN
        RAISE EXCEPTION 'finished fetch/context is immutable' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END $$;
DROP TRIGGER immutable_finished_fetch ON news.feed_fetch_attempts;
CREATE TRIGGER immutable_finished_fetch BEFORE UPDATE OR DELETE ON news.feed_fetch_attempts
    FOR EACH ROW EXECUTE FUNCTION news.protect_finished_fetch();

CREATE TRIGGER immutable_source_delete BEFORE DELETE ON news.sources
    FOR EACH ROW EXECUTE FUNCTION news.reject_immutable_change();
CREATE TRIGGER immutable_feed_delete BEFORE DELETE ON news.feeds
    FOR EACH ROW EXECUTE FUNCTION news.reject_immutable_change();
CREATE TRIGGER immutable_origin_delete BEFORE DELETE ON news.reporting_origins
    FOR EACH ROW EXECUTE FUNCTION news.reject_immutable_change();
CREATE TRIGGER immutable_source_article_delete BEFORE DELETE ON news.source_articles
    FOR EACH ROW EXECUTE FUNCTION news.reject_immutable_change();
CREATE TRIGGER immutable_thread_delete BEFORE DELETE ON news.threads
    FOR EACH ROW EXECUTE FUNCTION news.reject_immutable_change();

-- 6. Tighten capture_citation_origin: fix search_path, block superseded revisions and
--    withdrawn stories, and safely guard non-array section blocks.
CREATE OR REPLACE FUNCTION news.capture_citation_origin() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,news,pg_temp AS $$
DECLARE
    owner_story text;
    rev_number integer;
    body jsonb;
    story_state text;
    reviewing text;
    selected_version bigint;
BEGIN
    SELECT r.story_id,r.number,r.body,s.state,s.review_state
    INTO owner_story,rev_number,body,story_state,reviewing
    FROM news.story_revisions r JOIN news.stories s ON s.id=r.story_id
    WHERE r.id=NEW.revision_id FOR UPDATE OF s;
    IF NOT FOUND THEN RAISE EXCEPTION 'citation revision missing' USING ERRCODE='23503'; END IF;
    IF story_state='withdrawn' THEN
        RAISE EXCEPTION 'withdrawn stories cannot accept new citations' USING ERRCODE='23514';
    END IF;
    IF EXISTS(SELECT 1 FROM news.editorial_reviews WHERE revision_id=NEW.revision_id)
       OR EXISTS(SELECT 1 FROM news.publication_events WHERE revision_id=NEW.revision_id)
       OR EXISTS(SELECT 1 FROM news.story_revisions newer WHERE newer.story_id=owner_story AND newer.number>rev_number) THEN
        RAISE EXCEPTION 'reviewed or superseded citations require a new revision' USING ERRCODE='23514';
    END IF;
    IF EXISTS(SELECT 1 FROM news.stories WHERE id=owner_story AND current_revision_id=NEW.revision_id)
       AND reviewing<>'draft' THEN
        RAISE EXCEPTION 'citation changes must precede review' USING ERRCODE='23514';
    END IF;
    IF NEW.anchor_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(body)='array' THEN body ELSE '[]'::jsonb END) b WHERE
            (b->>'type'='claim' AND b->>'id'=NEW.anchor_id) OR
            (b->>'type'='section' AND EXISTS(SELECT 1 FROM jsonb_array_elements(
                CASE WHEN jsonb_typeof(b->'blocks')='array' THEN b->'blocks' ELSE '[]'::jsonb END) c
                WHERE c->>'type'='claim' AND c->>'id'=NEW.anchor_id))
    ) THEN RAISE EXCEPTION 'citation anchor is not in the body' USING ERRCODE='23514'; END IF;
    SELECT origin_version INTO selected_version FROM news.source_articles WHERE id=NEW.source_article_id;
    IF NOT FOUND THEN RAISE EXCEPTION 'citation source missing' USING ERRCODE='23503'; END IF;
    NEW.origin_version:=COALESCE(NEW.origin_version,selected_version);
    IF NEW.origin_version>selected_version THEN
        RAISE EXCEPTION 'origin evidence is not finalized' USING ERRCODE='23514';
    END IF;
    IF NEW.origin_version=0 THEN
        NEW.origin_assertion_id:=NULL; NEW.origin_state:='unknown'; NEW.origin_snapshot:='[]'; NEW.origin_basis:=NULL;
    ELSE
        SELECT id,state,public_basis INTO NEW.origin_assertion_id,NEW.origin_state,NEW.origin_basis FROM news.article_origin_assertions
        WHERE source_article_id=NEW.source_article_id AND version=NEW.origin_version;
        IF NOT FOUND THEN RAISE EXCEPTION 'citation origin evidence missing' USING ERRCODE='23503'; END IF;
        SELECT COALESCE(jsonb_agg(jsonb_build_object('id',origin_id,'name',captured_name) ORDER BY origin_id),'[]'::jsonb)
        INTO NEW.origin_snapshot FROM news.article_origin_labels WHERE assertion_id=NEW.origin_assertion_id;
    END IF;
    IF EXISTS(SELECT 1 FROM news.citations WHERE revision_id=NEW.revision_id AND source_article_id=NEW.source_article_id
        AND origin_version<>NEW.origin_version) THEN
        RAISE EXCEPTION 'one revision must use one origin snapshot per source record' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END $$;

-- 7. Targeted performance indexes and duplicate index cleanup.
CREATE INDEX edition_entries_story ON news.edition_entries(story_id,edition_id);
CREATE INDEX editorial_reviews_revision ON news.editorial_reviews(revision_id,id DESC);
CREATE INDEX source_observations_quarantined ON news.source_observations(attempt_id) WHERE disposition='quarantined';
CREATE INDEX stories_updated_keyset ON news.stories(updated_at DESC NULLS LAST,id);
CREATE INDEX stories_published_id ON news.stories(id) WHERE state='published';
CREATE INDEX publication_events_story_id_desc ON news.publication_events(story_id,id DESC);
CREATE INDEX editions_published_tz_date ON news.editions(publication_timezone,edition_date DESC,id DESC) WHERE state='published';
DROP INDEX IF EXISTS news.thread_stories_story;
