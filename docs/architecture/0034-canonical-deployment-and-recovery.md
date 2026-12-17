# ADR 0034: Canonical single-host Docker Compose deployment and recovery model

- **Status:** Accepted
- **Date:** 2026-12-17
- **Related issues:** #46 (O05), #5 (F04), #47 (O06)

## Context

The repository historically accumulated contradictory deployment paths: a Compose file running
Next.js + Postgres, three unused Rust mock Dockerfiles (`api`, `ai`, `scraper`), duplicate
Kubernetes manifests with placeholder images and an `emptyDir` database volume, and two
retired push-to-main workflows.

## Decision

1. **Single primary deployment path**: Docker Compose (`docker/docker-compose.rust.yml`,
   replacing `docker/docker-compose.yml` during #49 cutover) running `postgres:18-alpine` with a
   named persistent volume (`worldnews_pgdata:/var/lib/postgresql`) and the multi-stage locked
   Rust image (`docker/Dockerfile.world-news`).
2. **Archived Kubernetes path**: `k8s/` manifests are archived/deprecated in `k8s/README.md`
   because single-host operation does not justify Kubernetes cluster overhead.
3. **Immutable image tags and least privilege**: `world-news` runs as non-root UID `10001` on
   a `read_only` root filesystem with `no-new-privileges:true`, CA certificates installed for
   outbound HTTPS feeds, and built-in zero-`curl` CLI probes (`--healthcheck` and
   `--healthcheck-worker`). Worker execution is strictly opt-in (`--profile worker`,
   `--work-intake-once`) with a separate `WORKER_DATABASE_URL`.
4. **Release gate separation**: PR verification (`checks.yml`, `foundation.yml`,
   `deployment-policy.yml`) remains strictly separated from image publication and live
   deployment (`release-guard.yml` remains active until concrete environment approval).
5. **Measured recovery drills**: `scripts/drill_recovery.py` rehearses Postgres 18 volume
   persistence, `pg_dump -Fc` / `pg_restore --exit-on-error` into a fresh volume with full
   story/revision/citation/translation/edition integrity checks, and schema upgrade/rollback
   compatibility checks.
