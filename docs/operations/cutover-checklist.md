# Rust Cutover Checklist and Final Backlog Disposition (#49)

> **Live release hold:** This checklist prepares the exact release, verification, and rollback steps for an authorized operator. Merging `#49` makes the verified Rust stack authoritative in **source control**; it does **not** deploy, migrate live databases, stop a live Jarvis writer, or switch public traffic.

## 1. Pre-cutover prerequisites (operator-verified on target host)

1. Confirm explicit operator authorization for the specific target host, database, and maintenance window.
2. Run host discovery on the current stack:
   - Inspect running PostgreSQL container mounts (`docker inspect <pg-container> --format '{{json .Mounts}}'`) and verify `/var/lib/postgresql` Postgres 18 parent mount layout before any container recreation (`docs/operations/deployment.md`).
   - Run `cargo audit` / `cargo deny check` against the exact release commit SHA and perform a staging browser visual/print/a11y check on the `#34`–`#43` templates (recorded as deferred from local runs in `docs/evidence/release-readiness.md`).
3. Provision least-privilege PostgreSQL roles outside Git:
   - `MIGRATION_DATABASE_URL` (schema owner for `--migrate` and `--import-legacy --apply` only)
   - `DATABASE_URL` (public reader: `SELECT` on `news.schema_version` + `news.public_*` views, `EXECUTE` on `news.resolve_public_thread(text)`)
   - `EDITOR_DATABASE_URL` (editorial/admin role, active only with `NEWS_ADMIN_ENABLED=true`)
   - `WORKER_DATABASE_URL` (optional `--profile worker` intake/job role)
4. Build and tag the exact immutable container image from the verified commit:
   ```sh
   export WORLDNEWS_IMAGE_TAG="sha-$(git rev-parse --short=12 HEAD)"
   docker build -f docker/Dockerfile.world-news -t "world-news:${WORLDNEWS_IMAGE_TAG}" .
   ```

## 2. Exact cutover & migration sequence

Follow `docs/jarvis-handoff.md` and `docs/operations/backup-restore.md` strictly:

```sh
# Step 1 — Freeze legacy Jarvis writer (requires explicit operator approval).
# Step 2 — Take & verify pre-cutover golden PostgreSQL dump (credentials via PGPASSFILE / PGPASSWORD).
pg_dump --host=127.0.0.1 --port=5433 --username=worldnews --format=custom \
  --file="worldnews-pre-cutover-$(date -u +%Y%m%dT%H%M%SZ).dump" worldnews
pg_restore --list worldnews-pre-cutover-*.dump | head -n 40

# Step 3 — Dry-run legacy archive export and inspect quarantine/counts (zero DB writes).
docker run --rm --read-only --security-opt no-new-privileges:true \
  -v /path/to/export:/export:ro "world-news:${WORLDNEWS_IMAGE_TAG}" \
  --import-legacy /export/legacy-stories.json --dry-run

# Step 4 — Apply Schema 22 migrations and idempotent legacy import.
docker run --rm --network host -e APP_ENV=production -e DATABASE_URL="$MIGRATION_DATABASE_URL" \
  "world-news:${WORLDNEWS_IMAGE_TAG}" --migrate
docker run --rm --network host -e APP_ENV=production -e DATABASE_URL="$MIGRATION_DATABASE_URL" \
  -v /path/to/export:/export:ro "world-news:${WORLDNEWS_IMAGE_TAG}" \
  --import-legacy /export/legacy-stories.json --apply

# Step 5 — Bootstrap initial local publisher account (interactive stdin password).
docker run --rm -i --network host -e APP_ENV=production -e DATABASE_URL="$MIGRATION_DATABASE_URL" \
  "world-news:${WORLDNEWS_IMAGE_TAG}" --create-admin "<publisher-username>" publisher

# Step 6 — Validate config and start canonical Rust Compose stack.
docker compose -f docker/docker-compose.yml config --quiet
docker compose -f docker/docker-compose.yml up -d postgres world-news
```

## 3. Release smoke-test checklist (run before switching reverse proxy)

- [ ] `docker exec <world-news-container> /usr/local/bin/world-news --healthcheck` exits `0`.
- [ ] `GET http://127.0.0.1:3001/health/live` → `200 OK` (`{"status":"ok"}`).
- [ ] `GET http://127.0.0.1:3001/health/ready` → `200 OK` (`{"status":"ready","database":"ok","schema":"ok"}`).
- [ ] `GET /`, `GET /edition/<latest-date>`, `GET /story/<legacy-id>`, `GET /archive`, `GET /recherche?q=...`, `GET /sujets`, `GET /feed.xml`, `GET /atom.xml`, `GET /sitemap.xml`, `GET /robots.txt` all return `200 OK` with expected content, `ETag`, and `X-Request-Id`.
- [ ] `GET /admin/status` and `GET /admin/metrics` return `401` unauthenticated and `200` when signed in as an authorized editor/publisher.
- [ ] Switch host TLS reverse proxy to `127.0.0.1:3001` only after every box above is green.

## 4. Rollback commands & migration compatibility

- **Same-schema code rollback (Schema 22 → Schema 22):**
  ```sh
  export WORLDNEWS_IMAGE_TAG="sha-<previous-schema22-sha>"
  docker compose -f docker/docker-compose.yml up -d world-news
  ```
- **Full cutover rollback (revert to pre-cutover state):**
  1. Switch host TLS reverse proxy back to the preserved pre-cutover backend immediately.
  2. Stop `world-news` (`docker compose -f docker/docker-compose.yml stop world-news`).
  3. Never hand-edit `news._sqlx_migrations`; restore the golden `pg_dump -Fc` snapshot into a fresh volume/database per `docs/operations/upgrade-rollback.md` if cross-schema rollback is needed.

## 5. Final disposition of backlog issues (#1–#49)

| Issues | Scope | Disposition |
| --- | --- | --- |
| `#2`–`#4`, `#9` | Foundation baseline, pinned GADS, ADR 0001, editorial policy | **Completed & merged** (`PR #50`). |
| `#6`–`#8` | Transitional admin protection, honest errors, reproducible CI | **Completed & merged** (`PR #51`; transitional Next.js stack retired cleanly in `#49`). |
| `#5` | Persistent Postgres 18 storage strategy & backup/restore drills | **Completed in source & disposable drills** (`PR #51`, `PR #93`, `docs/evidence/recovery-drill.md`; K8s `emptyDir` manifests retired per ADR 0034; live production mount inspection remains held pending host access). |
| `#10`–`#18`, `#19`–`#22`, `#25`–`#29` | Rust foundation, owned schema, legacy import, reader routes, auth, revisions, registry, intake, worker, pipeline UI, threads, structured content, citations, length, manual editor workflow | **Completed & merged** (`PR #52`–`#84`). |
| `#30`–`#31` | Edition composition UI & immutable published edition snapshots | **Completed & merged** (`063ae26`, `f5e4819`). |
| `#32`–`#33` | Optional AI drafting adapter (disabled by default) & revision-aware translations | **Completed & merged** (`PR #88`; optional live AI provider execution remains **explicitly disabled/deferred** by policy). |
| `#34`–`#36` | Rust newspaper design system, broadsheet editions, provenance & citations | **Completed & merged** (`PR #89`). |
| `#37`–`#39`, `#24` | Stable archive, indexed multilingual search (completing `#24` consumers), developing-story timelines | **Completed** (`PR #90`). |
| `#40`–`#43` | Accessibility/French localisation, device-local preferences, RSS/Atom/sitemaps/JSON-LD, A4/Letter print layouts | **Completed** (`PR #91`). |
| `#44`–`#45` | Structured telemetry, truthful health/CLI probes, ETag caching & performance benchmarks | **Completed** (`PR #92`, `docs/evidence/performance.md`). |
| `#46`–`#47` | Canonical Docker/Compose deployment path & rehearsed backup/restore/upgrade drills | **Completed** (`PR #93`, `docs/evidence/recovery-drill.md`; live deployment held). |
| `#48`, `#23` | End-to-end Jarvis-free/AI-free parity, security boundaries & release QA | **Completed** (`PR #94`, `docs/evidence/release-readiness.md`; live Jarvis writer stop remains held pending explicit operator authorization). |
| `#49` | Retire Next.js & obsolete mock crates, authoritative Rust cutover preparation | **Completed in source** (`PR #95`; live traffic switching remains explicitly held pending operator authorization). |
| **Deferred / Held (not marked complete)** | Live host discovery, live database migration, live Jarvis writer shutdown, live reverse-proxy traffic switch, live production backups, optional remote AI provider enablement | **Explicitly held** pending environment-specific operator authorization. |
