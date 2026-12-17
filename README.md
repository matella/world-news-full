# World News

Authoritative Rust newspaper publishing and reading platform (**Axum + SQLx/PostgreSQL 18 + Askama**), operating independently with **zero Node.js, zero Jarvis, and zero required AI provider**.

> **Release boundary:** Source cutover preparation (`#49`) is complete in this repository. Live deployment, database migration, external writer retirement, and traffic switching remain explicitly held behind manual operator authorization (`.github/workflows/release-guard.yml`, [docs/operations/cutover-checklist.md](docs/operations/cutover-checklist.md)).

## Architecture & governance

- **Application:** `backend/news/` (`world-news` crate) — public broadsheet reader, archive, indexed multilingual search, developing-story timelines, RSS/Atom/sitemaps, print layouts, protected editorial workbench, edition composer, revision-aware translations, optional disabled-by-default AI drafting adapter, and explicit bounded intake worker.
- **Configuration & policy:** `config/editorial.json` (manual publication, `ai_drafting_enabled: false`) and `config/taxonomy.json` (shared topics, geography, and sections).
- **Deployment:** `docker/Dockerfile.world-news` and `docker/docker-compose.yml` (PostgreSQL 18 persistent named volume + non-root Rust binary + opt-in `--profile worker`).
- **Governance & ADRs:** Coding agents must read [AGENTS.md](AGENTS.md) and [gads/PROJECT.md](gads/PROJECT.md). Architectural decisions live in `docs/architecture/` (`0001`–`0034`); implementation and verification records live in [docs/implementation-plan.md](docs/implementation-plan.md) and `docs/evidence/`.

## Quick start (local, no Node / Jarvis / AI required)

Requirements: pinned Rust toolchain (`rust-toolchain.toml`, Rust 1.91) and PostgreSQL 18 (or Docker for isolated disposable tests).

```bash
# 1. Verify formatting, strict lints, unit tests, and build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked

# 2. Validate configuration (requires explicit DATABASE_URL)
DATABASE_URL="postgres://worldnews:...@127.0.0.1:5433/worldnews" \
  cargo run -p world-news --locked -- --check-config

# 3. Apply owned migrations (against an authorised disposable/staging DB)
DATABASE_URL="postgres://worldnews:...@127.0.0.1:5433/worldnews" \
  cargo run -p world-news --locked -- --migrate

# 4. Run the web application (default bind 127.0.0.1:3001)
DATABASE_URL="postgres://reader:...@127.0.0.1:5433/worldnews" \
  cargo run -p world-news --locked
```

## Verification suites

```bash
python3 scripts/check_foundation.py
python3 scripts/check_secrets.py
python3 scripts/check_deployment_policy.py
python3 scripts/test_rust_runtime.py
python3 scripts/test_database.py
python3 scripts/test_persistence.py
python3 scripts/drill_recovery.py
python3 scripts/benchmark_rust.py
```

## Operations & cutover documentation

- [Canonical deployment guide](docs/operations/deployment.md)
- [Backup, restore & cutover runbook](docs/operations/backup-restore.md)
- [Schema upgrade & rollback runbook](docs/operations/upgrade-rollback.md)
- [Jarvis writer handoff](docs/jarvis-handoff.md)
- [Cutover checklist & backlog disposition](docs/operations/cutover-checklist.md)
- [Telemetry & health checks](docs/operations/telemetry.md)
- [Performance guide & evidence](docs/evidence/performance.md)
- [Release readiness & QA evidence](docs/evidence/release-readiness.md)
