# Release Readiness, Parity and QA Evidence (#48, #23)

> **Scope disclaimer:** This report records reproducible local and CI engineering verification against synthetic fixtures and disposable PostgreSQL 18 instances. It is **not** a third-party security certification, penetration test, or authorization to deploy, switch live traffic, or stop any live external writer.

## Scope

- **Branch / baseline:** `feat/e2e-parity-and-release-qa` (covering `#48` [O07] and completing `#23` [I06] independent edition acceptance on top of `#30`–`#47`).
- **Areas reviewed and verified:**
  1. Complete Jarvis-free, AI-free independent publication lifecycle (`backend/news/tests/release_parity.rs`).
  2. Security boundaries across authentication, RBAC, CSRF/Origin enforcement, XSS/unsafe URL rejection, SSRF/DNS pinning, private draft/note isolation, request limits, and fenced job replay.
  3. Migration and route parity against the baseline (required public routes, legacy archive IDs and provenance preservation, revision-aware translations, thread history, and article-length budgets).
  4. Operational readiness: telemetry, performance (`docs/evidence/performance.md`), deployment packaging, and Postgres 18 backup/restore/upgrade drills (`docs/evidence/recovery-drill.md`).
  5. Dependency, license, secret, foundation, and deployment-policy scans.

## Defect found and resolved during E2E verification

| Severity | Location | Finding | Resolution |
|---|---|---|---|
| High | `backend/news/src/operations.rs` (`Operations::pipeline_metrics`) | Queried `news.extraction_jobs.updated_at`, which does not exist in Migration 12 (`12_extraction_jobs.sql` defines `created_at` and `available_at`). Caused authenticated `GET /admin/status` and `GET /admin/metrics` to return `503`. | Updated query to `GREATEST(created_at, available_at) >= now() - interval '24 hours'`; verified `200 OK` on `/admin/status` (`"schema":"ok"`) and `/admin/metrics` (`worldnews_schema_ready 1`) in `release_parity`. |

## Executed checks and exact results

| Check | Command | Result |
|---|---|---|
| Rust formatting | `cargo fmt --all -- --check` | **Passed** |
| Strict Clippy | `cargo clippy --workspace --all-targets --locked -- -D warnings` | **Passed** |
| Workspace unit tests | `cargo test --workspace --locked` | **Passed** (73 `world-news` unit tests, 0 failures) |
| End-to-end independent parity & security suite | `cargo test -p world-news --test release_parity --locked -- --ignored --nocapture` (disposable `postgres:18-alpine`) | **Passed** (1/1 in 2.70 s) |
| Foundation & GADS integrity | `python scripts/check_foundation.py` | **Passed** (35 pinned GADS files, editorial settings `ai_drafting_enabled=false` & `automatic_publication_enabled=false`, 4 legacy fixture rows) |
| Secret pattern scan | `python scripts/check_secrets.py` | **Passed** (no common private-key/provider-token patterns in tracked files) |
| Deployment policy guard | `python scripts/check_deployment_policy.py` & `python scripts/test_deployment_policy.py` | **Passed** (4/4 unit tests; exact manual release hold intact) |
| Performance & concurrency benchmark | `python scripts/benchmark_rust.py` | **Passed** (recorded in `docs/evidence/performance.md`: all route p95 ≤ 47.24 ms, 16 concurrent readers 175.8 req/s, ETag 304 + correction invalidation, CLI health probes) |
| Backup, restore & upgrade drill | `python scripts/drill_recovery.py` | **Passed** (recorded in `docs/evidence/recovery-drill.md`: Postgres 18 `/var/lib/postgresql/18/docker` durability, pre-migration 503 guard, Schema 22 migrate, `pg_dump -Fc` / `pg_restore --exit-on-error`, restored HTTP smoke) |
| Dependency & license inventory | `cargo tree --locked -p world-news --depth 1` + `cargo metadata --format-version 1 --locked` | **Passed** (28 direct dependencies; 426 resolved crates in workspace lockfile; 0 unspecified licenses; 0 GPL/AGPL-only crates; permissive MIT/Apache-2.0/BSD/ISC/Zlib/Unicode-3.0/CDLA-Permissive-2.0 plus 6 MPL-2.0 crates: `ascii_utils`, `cssparser`, `cssparser-macros`, `dtoa-short`, `fast_chemail`, `selectors`) |

## Security boundary coverage matrix

| Boundary | Verification source | Status |
|---|---|---|
| Authentication & RBAC (`Editor` vs `Publisher`, unauthenticated denial) | `tests/auth.rs`, `tests/editions.rs`, `tests/release_parity.rs` (unauthenticated `/admin/status` & `/admin/metrics` → `401`, editor `POST /admin/editions/{id}/publish` → `403`) | **Passed** |
| CSRF & `Origin` validation | `auth::tests`, `tests/auth.rs`, `tests/release_parity.rs` (cross-origin `POST /admin/logout` → `403`) | **Passed** |
| XSS escaping & unsafe URL rejection | `content::tests`, `tests/http.rs`, `tests/structured_content.rs`, `tests/release_parity.rs` (`<script>xss</script>` escaped across `/`, `/edition/{date}`, `/story/{id}`, `/archive`, `/recherche`, `/feed.xml`, `/atom.xml`, `/sitemap/stories/1.xml`) | **Passed** |
| SSRF / non-public DNS rejection | `intake::http::tests::nonpublic_and_mixed_dns_answers_are_rejected`, `tests/intake.rs` | **Passed** |
| Private draft & internal review note isolation | `tests/workflow.rs`, `tests/release_parity.rs` (draft returns `404` and is absent from `/recherche`, `/feed.xml`, `/sitemap/stories/1.xml`; private review note absent from all public routes; withdrawn story returns `410` with zero prose and is removed from feeds/search/sitemap) | **Passed** |
| Request limits, CSP & safe headers | `web::tests::live_and_error_boundaries_are_safe_without_database` (server-owned `x-request-id`, strict CSP with zero JS on admin, `X-Robots-Tag: noindex` on admin, bounded body sizes) | **Passed** |
| Fenced job replay & recovery | `tests/jobs.rs`, `tests/normalize.rs`, `tests/worker.rs` | **Passed** |
| Zero Jarvis & zero AI dependency | `tests/release_parity.rs` (`NEWS_ADMIN_ENABLED=true`, no Jarvis URL, `ai_drafting_enabled=false`, `automatic_publication_enabled=false`, full story + translation + edition publication verified) | **Passed** |

## Migration and route parity summary

| Capability | Verification | Status |
|---|---|---|
| Public routes (`/`, `/edition/{date}`, `/story/{id}`, `/archive`, `/recherche`, `/sujets`, `/sujets/{id}`, `/thread/{id}`, `/feed.xml`, `/atom.xml`, `/sitemap.xml`, `/sitemap/editions/{p}.xml`, `/sitemap/stories/{p}.xml`, `/robots.txt`, `/health/live`, `/health/ready`) | `tests/http.rs`, `tests/editions.rs`, `tests/reader_discovery.rs`, `tests/release_parity.rs` | **Passed** |
| Legacy IDs, translations & provenance preservation | `tests/legacy_import.rs`, `tests/release_parity.rs` (`legacy-a` preserved at `/story/legacy-a` and opt-in `?lang=fr`, historical attribution intact, zero Jarvis links) | **Passed** |
| Revision-aware translations (no revision mixing, stale detection, manual approval without AI) | `tests/ai_and_translations.rs`, `tests/release_parity.rs` | **Passed** |
| Developing-story timelines & merged-alias 301 redirects | `tests/threads.rs`, `tests/reader_discovery.rs` | **Passed** |
| Article-length budgets & honest reading estimates | `tests/length.rs`, `tests/editions.rs`, `scripts/check_foundation.py` | **Passed** |

## Coverage, checks not run, and known risks

- **Checks not run locally:**
  - Headless Chromium / Playwright visual, responsive, and print-to-PDF assertions against the `#34`–`#43` Rust reader templates were **not run** in this pass (automated HTML/CSS/JS semantic, CSP, `@layer print`, A4/Letter `@page`, and endpoint tests passed in `tests/reader_discovery.rs` and `tests/release_parity.rs`; interactive browser audit should be run in an authorised staging environment before switching public traffic).
  - `cargo-audit` / `cargo-deny` advisory database lookup was **not run** locally because neither subcommand is installed in this environment; run `cargo audit` / `cargo deny check` in CI or prior to image publication.
  - Full 24-suite `scripts/test_database.py` runs automatically in GitHub Actions `persistence` job on every PR (each newly added suite was verified directly against disposable `postgres:18-alpine` locally).
  - Real production host inspection, production database schema/size audit, live Jarvis writer handoff, and live TLS/reverse-proxy checks remain **blocked / unverified** by design under the release hold.
- **Known operational risks & rollback references:**
  - **Backward migration compatibility:** Schema 22 adds generated `search_vector` columns and extends `public_*` views; rolling back the binary without a compatible database dump requires following `docs/operations/upgrade-rollback.md`.
  - **Backup & restore procedure:** Follow `docs/operations/backup-restore.md` before any schema upgrade or cutover.
  - **Jarvis writer handoff:** Never stop a live Jarvis writer or switch traffic without following the staged authorization and single-writer checklist in `docs/jarvis-handoff.md`.

## Recommendation

**Approve for source integration (cutover preparation in #49)** — all automated backend, database, security-boundary, performance, and recovery checks pass in isolated disposable environments. Live deployment and traffic switching remain explicitly held pending environment-specific authorization, staging browser visual verification, and `cargo audit`.
