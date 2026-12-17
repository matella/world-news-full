# Schema Upgrade and Application Rollback Runbook (#47)

## Application / Schema compatibility contract

`world-news` checks `news.schema_version` (`news._sqlx_migrations`) against its compiled-in
`MIGRATOR` checksums on every `/health/ready` and reader request (`persistence::schema_available`).
A binary compiled for Schema `N` refuses to serve traffic against Schema `N-1` or `N+1`
(returning `503 Service Unavailable`, never silently corrupting data).

| Schema version | Major additions | Binary compatibility | Rollback strategy |
| --- | --- | --- | --- |
| 1–17 | Core schema, editions, auth, editorial workflow, registry, intake, jobs, threads, origins, citations, length | Exact version match required | Restore pre-upgrade dump if rolling back across migrations |
| 18 | `public_notices` adds initial publication notices | Schema-18 binary | Restore pre-18 dump or keep schema-18+ binary |
| 19 | `editions.lock_version` and `edition_actions` audit | Schema-19 binary | Restore pre-19 dump or keep schema-19+ binary |
| 20 | Schema hardening triggers, `SECURITY DEFINER` search paths, delete guards, indexes | Schema-20 binary | Restore pre-20 dump or keep schema-20+ binary |
| 21 | `ai_draft_jobs` table, `translations` standfirst/summary/provenance, `public_translations` update | Schema-21 binary | Restore pre-21 dump or keep schema-21+ binary |
| 22 | Multilingual `search_vector` generated columns + GIN indexes on `story_revisions`/`translations` | Schema-22 binary (current) | Restore pre-22 dump if reverting to Schema-21 binary; same-schema binary hotfix rollback requires no DB restore |

## Safe application rollback vs irreversible data changes

- **Same-schema code rollback (fast, reversible):** When rolling back between two application
  commits that share the exact same schema version (e.g. both Schema 22), swap
  `WORLDNEWS_IMAGE_TAG` to the previous immutable tag and restart `world-news`. No database
  migration rollback is needed.
- **Cross-schema rollback (stateful, requires pre-upgrade backup):** Never hand-edit
  `news._sqlx_migrations` or drop audit/revision tables to fake a downgrade. Always take a
  verified `pg_dump -Fc` snapshot immediately before running `world-news --migrate`, and
  restore that snapshot into a fresh volume/database if a cross-schema rollback is required.
- **Irreversible data actions:** Live lawful redactions, source text purges (`MetadataOnly`),
  or newly published editions created after an upgrade are lost if restoring a pre-upgrade
  snapshot; export any post-upgrade editorial changes before restoring.
