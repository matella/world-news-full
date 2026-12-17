# Backup, Restore and Cutover Runbook (#47, #5)

## Backup scope

Every backup cycle covers:
1. **PostgreSQL logical dump** (custom compressed format `-Fc` covering the `news` schema and
   any remaining `public` legacy archive tables during migration).
2. **Non-database versioned/operational assets**:
   - `config/editorial.json` and `config/taxonomy.json` (or operator override files referenced
     by `NEWS_EDITORIAL_CONFIG` / `NEWS_TAXONOMY_CONFIG`).
   - External secret inventory (stored in the host's secret manager, **never** in Git or
     alongside unencrypted dumps).
   - Release artifact manifest (exact immutable `WORLDNEWS_IMAGE_TAG` / commit SHA and schema
     migration version).

## Retention, access and encryption guidance

- Recommended retention: daily dumps retained 14 days, weekly dumps retained 8 weeks,
  pre-migration / pre-cutover golden snapshots retained until post-cutover sign-off plus 30 days.
- Encrypt off-host backups at rest (e.g. `age` or host KMS/GPG) and restrict permissions
  (`chmod 600`); transfer only over TLS/SSH.
- Never claim production backups exist based on configuration alone; verify with periodic
  isolated restore drills (`python3 scripts/drill_recovery.py`).

## Versioned backup and restore commands (no embedded credentials)

Provide credentials via `PGPASSFILE` or environment `PGPASSWORD` in an operator shell:

```sh
# 1. Backup (custom format, schema + data)
pg_dump --host=127.0.0.1 --port=5433 --username=worldnews --format=custom \
  --file="worldnews-$(date -u +%Y%m%dT%H%M%SZ).dump" worldnews

# 2. Verify dump table of contents before moving on
pg_restore --list worldnews-YYYYMMDDTHHMMSSZ.dump | head -n 40

# 3. Restore into a fresh isolated database
createdb --host=127.0.0.1 --port=5433 --username=worldnews worldnews_restore_check
pg_restore --host=127.0.0.1 --port=5433 --username=worldnews \
  --exit-on-error --dbname=worldnews_restore_check worldnews-YYYYMMDDTHHMMSSZ.dump
```

## Cutover writer ownership, downtime window and rollback triggers

- **Single-writer invariant**: never run the legacy Jarvis writer and Rust editorial/worker
  writers concurrently against overlapping tables.
- **Planned cutover window** (assumption, unverified against live traffic): 15–30 minutes
  maintenance/read-only window:
  1. Freeze legacy Jarvis writer (requires explicit operator approval).
  2. Take pre-cutover `pg_dump -Fc` snapshot and verify `pg_restore --list`.
  3. Export final legacy JSON/rows, run `world-news --import-legacy FILE --dry-run` (review
     quarantine/counts), then `world-news --migrate` and `world-news --import-legacy FILE --apply`.
  4. Verify `/health/ready == 200`, smoke-test `/`, `/edition/{latest}`, `/story/{legacy-id}`,
     `/archive`, `/recherche`, `/sujets`, `/feed.xml`, and `/admin/login`.
  5. Switch reverse proxy to `127.0.0.1:3001`.
- **Immediate rollback triggers**: `/health/ready != 200`, unexpected `5xx` error rate, missing
  historical stories or broken legacy IDs, or unauthorized draft exposure. Rollback switches
  reverse proxy back to the preserved pre-cutover target and keeps the pre-cutover DB dump intact.
