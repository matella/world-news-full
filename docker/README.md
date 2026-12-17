# Docker Compose (`docker/`)

This directory defines the single canonical deployment stack for the authoritative Rust
`world-news` application (ADR 0034):

- `Dockerfile.world-news` — multi-stage locked Rust 1.91 build → `debian:bookworm-slim` runtime
  with `ca-certificates`, non-root user `10001:10001`, and built-in `world-news --healthcheck`.
- `docker-compose.yml` — `postgres:18-alpine` (persistent named volume `worldnews_pgdata`
  mounted at `/var/lib/postgresql`, bound to `127.0.0.1:5433:5432`) + `world-news` web app
  (immutable `${WORLDNEWS_IMAGE_TAG}`, `read_only: true`, loopback `127.0.0.1:3001:3001`) +
  opt-in `--profile worker` (`world-news --work-intake-once`).

Read [docs/operations/deployment.md](../docs/operations/deployment.md),
[docs/operations/backup-restore.md](../docs/operations/backup-restore.md), and
[docs/operations/cutover-checklist.md](../docs/operations/cutover-checklist.md) before running
against any non-disposable environment.

## Required environment variables

- `WORLDNEWS_DB_PASSWORD`: PostgreSQL password for the `worldnews` database owner
- `WORLDNEWS_IMAGE_TAG`: immutable image tag (e.g. `sha-<commit>`)
- `DATABASE_URL`: least-privilege public-reader PostgreSQL connection URL
- `PUBLIC_URL`: canonical HTTPS public origin
- Optional: `EDITOR_DATABASE_URL` + `NEWS_ADMIN_ENABLED=true` for protected `/admin/*` editorial UI
- Optional: `WORKER_DATABASE_URL` when running `--profile worker`

## Build & validate locally

```bash
docker build -f docker/Dockerfile.world-news -t world-news:local .
docker compose -f docker/docker-compose.yml config --quiet
```
