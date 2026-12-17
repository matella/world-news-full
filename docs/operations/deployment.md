# Canonical Deployment Guide (#46, #5)

See ADR 0034 (`docs/architecture/0034-canonical-deployment-and-recovery.md`) and
`docs/operations/code-integration.md`.

## Supported path: Docker Compose

- **Image definition:** `docker/Dockerfile.world-news` (multi-stage locked Rust 1.91 build →
  `debian:bookworm-slim` runtime with `ca-certificates`, non-root `UID 10001`, built-in
  `world-news --healthcheck` probe).
- **Stack layout:** `docker/docker-compose.rust.yml`
  - `postgres`: `postgres:18-alpine`, `stop_grace_period: 60s`, named volume
    `worldnews_pgdata` mounted at `/var/lib/postgresql` (required Postgres 18 parent mount),
    bound to `127.0.0.1:5433:5432`.
  - `world-news`: immutable `${WORLDNEWS_IMAGE_TAG}` tag, `read_only: true`,
    `no-new-privileges:true`, loopback-bound `127.0.0.1:3001:3001` behind host TLS reverse proxy.
  - `worker`: opt-in `--profile worker` running `world-news --work-intake-once` with isolated
    `WORKER_DATABASE_URL`.

## Database role separation (no embedded credentials)

Provision three distinct PostgreSQL roles outside Git before live startup:
1. **Migration owner** (`MIGRATION_DATABASE_URL`, used only for explicit `world-news --migrate`
   and `--import-legacy --apply`).
2. **Public reader** (`DATABASE_URL`, `SELECT` strictly on `news.schema_version`,
   `news.public_*` views, and `EXECUTE` on `news.resolve_public_thread(text)`).
3. **Editorial writer** (`EDITOR_DATABASE_URL`, enabled only when `NEWS_ADMIN_ENABLED=true`)
   and optional **worker** (`WORKER_DATABASE_URL`, scoped to intake/job tables only).

## Preserving existing data before changing Postgres mounts (#5)

Production storage layout is **unverified** until authorised host discovery. Before changing
any live container or mount:
1. Inspect the running container mount (`docker inspect <pg-container> --format '{{json .Mounts}}'`).
2. Take a verified logical dump (`pg_dump -Fc`) to an external host directory and check its
   size and `pg_restore --list` output before stopping the old container.
3. Verify Postgres 18 parent mount (`/var/lib/postgresql`) versus legacy PGDATA path; never
   delete or prune an existing volume until the restored target passes all integrity checks.

## Approval boundaries

CI validates code, tests, and local builds only. Publishing container images, running live
migrations, stopping an external Jarvis writer, or switching reverse-proxy traffic require
explicit environment-specific operator approval.
