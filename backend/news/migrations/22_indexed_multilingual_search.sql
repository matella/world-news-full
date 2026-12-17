-- Indexed multilingual full-text search over published stories and reviewed/legacy translations (#38, #24).
-- Language configuration is selected explicitly per document with a documented `simple` fallback.

CREATE OR REPLACE FUNCTION news.search_regconfig(lang text) RETURNS regconfig
LANGUAGE sql IMMUTABLE STRICT SET search_path = pg_catalog, pg_temp AS $$
    SELECT CASE lower(split_part(COALESCE(lang, ''), '-', 1))
        WHEN 'fr' THEN 'pg_catalog.french'::regconfig
        WHEN 'en' THEN 'pg_catalog.english'::regconfig
        WHEN 'nl' THEN 'pg_catalog.dutch'::regconfig
        WHEN 'de' THEN 'pg_catalog.german'::regconfig
        WHEN 'es' THEN 'pg_catalog.spanish'::regconfig
        WHEN 'it' THEN 'pg_catalog.italian'::regconfig
        WHEN 'pt' THEN 'pg_catalog.portuguese'::regconfig
        ELSE 'pg_catalog.simple'::regconfig
    END;
$$;
GRANT EXECUTE ON FUNCTION news.search_regconfig(text) TO PUBLIC;

CREATE OR REPLACE FUNCTION news.extract_body_plain_text(body jsonb) RETURNS text
LANGUAGE sql IMMUTABLE STRICT SET search_path = pg_catalog, pg_temp AS $$
    SELECT COALESCE(
        (SELECT string_agg(part, ' ')
         FROM (
             SELECT COALESCE(b->>'text', '') AS part
             FROM jsonb_array_elements(CASE WHEN jsonb_typeof(body) = 'array' THEN body ELSE '[]'::jsonb END) b
             WHERE b->>'type' IN ('paragraph', 'heading', 'claim')
             UNION ALL
             SELECT COALESCE(c->>'text', '') AS part
             FROM jsonb_array_elements(CASE WHEN jsonb_typeof(body) = 'array' THEN body ELSE '[]'::jsonb END) b,
                  jsonb_array_elements(CASE WHEN jsonb_typeof(b->'blocks') = 'array' THEN b->'blocks' ELSE '[]'::jsonb END) c
             WHERE b->>'type' = 'section'
         ) parts
         WHERE part <> ''),
        ''
    );
$$;

ALTER TABLE news.story_revisions
    ADD COLUMN search_vector tsvector GENERATED ALWAYS AS (
        setweight(to_tsvector(news.search_regconfig(language), COALESCE(title, '')), 'A')
        || setweight(to_tsvector(news.search_regconfig(language), COALESCE(standfirst, '') || ' ' || COALESCE(summary, '')), 'B')
        || setweight(to_tsvector(news.search_regconfig(language), news.extract_body_plain_text(body)), 'C')
        || setweight(to_tsvector('pg_catalog.simple'::regconfig, COALESCE(title, '')), 'A')
    ) STORED;

ALTER TABLE news.translations
    ADD COLUMN search_vector tsvector GENERATED ALWAYS AS (
        setweight(to_tsvector(news.search_regconfig(language), COALESCE(title, '')), 'A')
        || setweight(to_tsvector(news.search_regconfig(language), COALESCE(standfirst, '') || ' ' || COALESCE(summary, '')), 'B')
        || setweight(to_tsvector(news.search_regconfig(language), news.extract_body_plain_text(body)), 'C')
        || setweight(to_tsvector('pg_catalog.simple'::regconfig, COALESCE(title, '')), 'A')
    ) STORED;

CREATE INDEX story_revisions_search_gin ON news.story_revisions USING GIN (search_vector);
CREATE INDEX story_revisions_topics_gin ON news.story_revisions USING GIN (topics);
CREATE INDEX story_revisions_geography_gin ON news.story_revisions USING GIN (geography);
CREATE INDEX translations_search_gin ON news.translations USING GIN (search_vector);

-- Append search_vector to existing restricted public views without altering column order or grants.
CREATE OR REPLACE VIEW news.public_revisions WITH (security_barrier=true) AS
SELECT r.id, r.story_id, r.title, r.standfirst, r.summary, r.body, r.language, r.format, r.kind,
       r.topics, r.geography, r.created_at,
       news.project_sourcing(CASE WHEN r.provenance#>>'{sourcing,schema}'='1'
           THEN r.provenance#>'{sourcing,package}' ELSE NULL END) AS sourcing,
       news.project_length_assessment(r.provenance->'length') AS length_metadata,
       r.search_vector
FROM news.story_revisions r
JOIN news.stories s ON s.id = r.story_id
WHERE s.state = 'published' AND (r.id = s.published_revision_id OR EXISTS (
    SELECT 1 FROM news.edition_entries entry JOIN news.editions ed ON ed.id = entry.edition_id
    WHERE entry.revision_id = r.id AND ed.state = 'published'
));

CREATE OR REPLACE VIEW news.public_stories WITH (security_barrier=true) AS
SELECT s.id, r.id AS revision_id, r.title, r.standfirst, r.summary, r.body, r.language, r.format, r.kind,
       r.topics, r.geography, s.created_at, s.updated_at, r.search_vector
FROM news.stories s
JOIN news.public_revisions r ON r.id = s.published_revision_id;

CREATE OR REPLACE VIEW news.public_translations WITH (security_barrier=true) AS
SELECT t.id, t.source_revision_id, t.language, t.number, t.title, t.body, t.disagreements,
       t.method, t.review_state, t.created_at, t.standfirst, t.summary, r.story_id,
       t.search_vector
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
