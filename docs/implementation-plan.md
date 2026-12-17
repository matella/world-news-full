# Implementation record

Roadmap: https://github.com/matella/world-news-full/issues/1

| Batch | Issues | Observable completion |
| --- | --- | --- |
| Foundation | #2, #3, #4, #9 | Baseline/fixtures, pinned GADS audit, ADR and editorial policy |
| Existing app safety | #5, #6, #7, #8 | Durable disposable DB, protected admin, honest errors, reproducible checks |
| Rust baseline | #10–#17 | Runnable web/config, owned schema, import, auth and revision primitives |
| Independent publishing | #18–#33 | Intake/jobs/editor/editions independent of Jarvis, citations/length rules |
| Reader migration | #34–#43 | Required routes and archives with accessible Rust templates |
| Release evidence | #44–#49 | Performance/health/recovery/integration evidence and cutover preparation |

Work on scoped branches/PRs. Completion of a branch is not merge, deployment or
issue closure; link exact evidence and keep remaining gates visible. P0 fixes
can advance once foundational rules are available. Follow issue dependencies;
if a prerequisite is only staged in a preceding branch, stack the PR explicitly.
Never mark 48 issues complete because a scaffold exists. Optional AI remains off.

Current production schema, exposure, storage and publisher are unverified. Local
source implementation and disposable tests continue without production access.

## Implementation history (all PRs #50–#71 merged)

- PR #50: baseline, GADS, ADR and editorial settings (#2/#3/#4/#9).
  Foundation CI passed; the available Codex task smoke and unavailable Claude CLI
  are documented in docs/gads-adoption.md. No Claude runtime certification is claimed.
- PR #51, based on #50: current-app safety/build/persistence (#5–#8).
  Local and CI verification passed; production/PVC/real-role steps remain unverified.
- PR #52, based on #51: #10, typed config/policy, bounded pool,
  escaped preparation template, health endpoints and real-process smoke test.
- Integration update: PR #72 retired both push-deployment workflows, then #50–#71
  merged in dependency order under the owner's explicit merge instruction. The
  integration head is 565cf47597a51ac16be3d28bd5c035bdb5a5bb7a. No live deployment
  occurred. Completed issues are closed; partial acceptance remains tracked.

- PR #53, based on #52: #11 owned schema, embedded migrations and restricted public
  views. Local disposable-DB verification and GitHub CI passed.
- PR #54, based on #53: #13 typed repositories, bounded pagination and transactional
  draft creation. Local verification and GitHub CI passed.
- PR #55, based on #54: #12 offline plan, explicit atomic apply,
  idempotent ledger and immutable archive snapshots. Unit, CLI and disposable-DB
  verification and GitHub CI passed; real production archive format remains unverified.
- PR #56, based on #55: #14 compatible public URLs, minimal escaped
  published-data views, safe request metadata, input/body/time limits and explicit
  missing/outage/unimplemented states. Restricted-reader DB and real-process checks
  and GitHub CI passed. Full reader design/parity remains in #34–#40.
- PR #57, based on #56: #15 explicit identity bootstrap, role checks,
  private expiring sessions, CSRF/logout, audit and separated DB credentials. Four
  fresh DB suites and Chromium form checks passed. Full editorial permission paths
  are now checked by #16's staged service; no real accounts were created. GitHub CI passed.
- PR #58, based on #57: #16 immutable revision/action history,
  exact-revision review, atomic publication/correction/withdrawal and live-session
  revalidation. All five DB suites and 23 unit tests passed, including concurrent
  edits, role-change locking and injected rollback. No publishing HTTP endpoint is
  exposed before the complete content/editor policy gates are implemented. GitHub CI passed.
- PR #59, based on #58: #17 protected versioned source/feed/origin
  configuration, explicit rights/storage/display policy, immutable private audit,
  soft disable and captured historical attribution. All six DB suites passed;
  no source is fetched or subscribed by registry operations. GitHub CI passed.
- PR #60, based on #59: #18 bounded RSS/Atom HTTP/parser services,
  destination/DNS pinning, due/retry status and durable metadata batches committed
  before cache advancement. 29 unit tests and seven DB suites passed. No startup
  polling loop, arbitrary production subscription or publication side effect. Both
  CI workflows passed.

- PR #61, based on #60: #19 deterministic URL identity, immutable
  entry observations and idempotent receipts; conservative conflicts/changes never
  overwrite existing article identity or text. All eight disposable DB suites and
  30 unit/in-process tests passed. Both CI workflows passed.

- PR #62, based on #61: #20 bounded inert HTML extraction,
  current rights/session checks, private provenance and removable publisher text,
  manual source links/notes and atomic original draft linkage. Nine fresh DB suites,
  33 unit/in-process tests and CLI/process checks passed. Both CI workflows passed.
  No public text reuse, startup worker or protected editor UI is implied.

- PR #63, based on #62: first #21 slice with fenced
  Postgres claims, leases, bounded retries, attempt/operator audit, explicit one-job
  CLI and atomic normalization acknowledgement. Ten disposable DB suites and
  34 unit/in-process tests passed; both CI workflows passed.
  Feed recovery advances in the next slice; machine extraction authority and daemon
  activation remain #21 gates.

- PR #64, based on #63: second #21 slice with leased attempts,
  stale/cache fences, abandoned-work recovery, retry budgets/source minimums,
  publisher controls, atomic machine normalization handoff and explicit CLI.
  Eleven disposable DB suites include process-kill/recovery and upgrade cases;
  34 unit/in-process and final CLI/process/strict checks passed; both CI workflows passed.

- PR #65, based on #64: third #21 slice with expiring
  publisher grants, separate machine snapshot attribution, fenced/rights-aware
  execution, retry/recovery and shared manual/machine source cooldowns. Twelve DB
  suites passed; final local checks/CI are recorded in the evidence and linked PR.

- PR #66, based on #65: fourth #21 slice with an explicit exact
  feed allowlist, opt-in granted extraction, capped stage work and interruption
  reporting. Thirteen disposable DB suites include full intake and real CLI
  timeout/default checks. Final local checks/CI are linked in the evidence/PR.

- PR #67, based on #66: #22 protected measured status,
  bounded source/feed/article/job screens, authorized configuration/recovery/grants,
  manual notes and original private drafts. Fourteen isolated DB suites and real
  Chromium source/feed/intake/draft/mobile checks passed; source storage removal
  requires explicit versioned confirmation. See docs/evidence/pipeline-admin.md.

- PR #68, based on #67: removes console links/configuration
  and the transitional admin's publisher status/ETA dependency while preserving
  archive data and legacy provenance. docs/jarvis-handoff.md prepares the staged
  single-writer cutover; live retirement/full edition journey remain gated.

- PR #69, based on #68: #24 explicit topic/geography policy, deterministic
  sections, unknown legacy proposals and versioned editorial overrides preserving
  content/citations/provenance/public snapshots. 40 Rust tests, fourteen DB suites,
  real admin classification and transitional science-grouping browser checks passed.
  See docs/evidence/taxonomy.md; edition/search consumers remain #30/#38.

- PR #70, based on #69: #25 primary subject identities, explicit
  update instants, deterministic public heads/counts, bounded queries and audited
  merge/split/undo. Fifteen DB suites include concurrent timeline resolution,
  reversal, ambiguity-preserving upgrade and private/withdrawn/alias bounds. Editor
  controls #29, search #38 and reader timelines #39 consume these core services.

- PR #71, based on #70: #26 explicit overview/full-body fields,
  plain claim/context/uncertainty blocks, bounded unique anchors and shared escaped
  public/private rendering. 43 Rust tests, sixteen DB suites and three Chromium
  workflows passed. No inferred legacy sections or rewritten prose. Citation/length
  acceptance remains #27/#28; rich-body rollback readers must support the format.

Next: #28 word budgets after the #27 citation-package gate passes,
article/citation/length/editor and edition policy. Independent edition-publication
acceptance remains gated on #29–#31; service success does not complete those issues
or authorize a live release.

## Integration and closure audit — 2026-11-14

The historical base references above describe implementation order, not current
open PRs. All #50–#71 were retargeted to main and merged with their CI-tested
source SHAs after #72 isolated code integration from deployment. Deployment-policy
run 43604828727 passed. No queued/running legacy deployment job was found before
the merges; post-merge active jobs were hosted Application checks, not deployment.

Roadmap #1 checkboxes are reconciled with issue completion. Keep #5 open for real
storage validation, #19 for article-origin follow-through, #23 for independent
edition handoff, and #24 for remaining consumers. #27 onward requires its own
acceptance evidence. The GADS issue permits explicit reporting of unavailable
runtimes; a missing Claude CLI is a documented compatibility limit, not a claim
that the installed hook ran. No live Jarvis, data, account, volume or traffic
change occurred. See docs/operations/code-integration.md for release boundaries.

## Article-origin and sourcing implementation

Merged #74 provides article-specific origin assertions, immutable citation evidence
and safe anchors; 17 DB suites, three Chromium flows and all PR checks passed. #19
is complete. The citation-package branch completes #27 with versioned mappings,
private original-method evidence, attributed disagreements, explicit count
definitions and a sourcing publication gate. Validation and remaining limits are
recorded in docs/evidence/citation-policy.md. Publication web controls still wait
for #28/#29, and complete edition/publication/release acceptance remains separate.

## Citation completion and article-length implementation

PR #75 merged at fbc487abbc626d016c28af76788614847d51166f after all three workflows
passed; #27 is closed with its 45-unit/18-DB/four-browser evidence. Article-length
work (#28) adds configurable ranges/language overrides, Unicode count-only rules,
revision-bound public exception reasons, current-policy publication checks, private
counter/form and honest reader estimates. See docs/article-length.md and ADR 0019;
its final verification is tracked in docs/evidence/article-length.md. No product
text is padded or shortened. Full article editor #29 and edition acceptance remain.

## Editor workbench model

PR #76 is merged and #28 closed after all PR workflows passed. The first #29 model
slice supplies bounded private draft filters/cursors, actual frozen evidence and
marked same-story proposals. Body corrections retain original lineage and replace
sourcing/length approval data; genuine historical corrections cannot manufacture a
new import or relabel archive identity. See ADR 0020 and docs/editor-workbench.md.
This does not complete the editor UI, publisher origin/thread controls or complete
review/publication/correction/withdrawal journey. No public write route is added.

## Private structured authoring

PR #77 is merged. The next #29 slice adds the authenticated draft board, plain
structured editing, nonpersistent reader preview and private revision saves with
explicit deletion and stale-edit recovery. See ADR 0021, docs/editor-authoring.md
and its evidence: 55 unit tests, 19 database suites and five Chromium flows passed
locally. Full source selection, publisher origin/thread controls and the complete
review/publication/correction/withdrawal journey remain; #29 stays open.

## Source-package authoring

PR #78 is merged at 251af25631118ea36888515dc86053fa39683789 after all three CI
workflows passed. The next #29 slice adds explicit document/claim selection,
public attribution/limits, private original-method justifications and attributed
disagreements. It uses immutable source-only revisions, pinned proof versions,
explicit capture after document changes, bounded choices and stale-input recovery.
See ADR 0022 and docs/editor-sources.md. Publisher origin/thread controls and the
full workflow remain open; no HTTP publication or live release is introduced.

## Human article-origin controls

PR #79 is merged at 84c7903d5c364d9dab42ec85db49da5905b00c63 after all workflows
passed. The next #29 slice adds actual current-evidence reads, publisher assertion
forms, retained/paged origin choices, immutable private details/history and stale
input recovery. New assertions require fresh private justification and retain
existing citation snapshots. See ADR 0023 and docs/article-origins.md. No schema,
provider, HTTP article-publication or live change is introduced. Origin registry/
thread administration and the complete editorial publication journey remain open.

## Stable origin registry interface

PR #80 is merged at d1ab93a7787d1769e83f4e72053cd00c3f76ac5d after all workflows
passed. The next #29 slice makes origin identities operable: bounded private
directory, explicit publisher creation, immutable identity/source association,
versioned availability/private-note updates and private audit history supporting
both stored event formats. See ADR 0024 and docs/source-registry.md. Registry
configuration remains separate from article evidence. No schema/dependency,
source HTTP, article-publication route or live change is introduced. Audited thread
controls and complete author/review/publish/correct/withdraw acceptance remain.

## Private thread workbench preparation

PR #81 is merged at c76ac6c86845dfa0d4e543d6116ad5f024c931a4 after all workflows
passed. The next #29 service slice adds bounded private thread/story metadata and
observational inverse previews. It fixes the mismatch between nullable stored
instants and a timestamp-required assign API: curators can explicitly declare an
unknown instant without inventing one. Known callers use Some; None stays unknown
through versioned corrections and undo/redo. See ADR 0025 and docs/story-threads.md.
No schema/dependency or curation/publication HTTP endpoint is added. Full audited
curation forms and complete article publication acceptance remain open.

## Audited thread curation interface

PR #82 is merged at 79abd5157c100017a60852a193d170af0afefa6b after all workflows
passed. The next #29 slice wires private thread navigation and explicit publisher
creation/edit/member/removal/split/merge/inverse forms into the existing service.
Known/unknown time choices do not manufacture recency. Merge has a distinct
nonpersistent review step; inverses are exact-state fenced and stale reasons stay
recoverable. See ADR 0026 and docs/story-threads.md. No direct graph SQL, source
HTTP, schema/dependency or article-publication endpoint is introduced. Complete
prepublication/review/publish/correct/withdraw acceptance still remains open.

## Complete manual article workflow

PR #83 is merged at d0ff8da392689db102041a13eadca096006a8bc1 after Application
44172914648, Foundation/GADS 44172914698 and Deployment policy 44172914713 passed.
The next #29 slice connects candidate checks, submission, private review,
publication, correction, withdrawal and read-only historical previews. Public
initial/correction/withdrawal notices exclude private notes/actors; withdrawn
article URLs return 410 without prose. Migration 18 changes only the existing
public-notice view and requires a compatible rollback binary. See ADR 0027 and
docs/editorial-workflow.md. Focused restricted HTTP and separate-role Chromium
journeys passed; full regression and PR gates are recorded in the evidence before
merge/issue closure. No live migration, release or article publication occurred.

## Edition preparation model

PR #84 is merged at 13ab2ed525e545fa0fae938ce71bd133f9a5eb4f after all workflows
passed (Application 44181046899, Foundation/GADS 44181046647, Deployment policy
44181046745), and #29 is closed. Its complete local evidence is 55 unit tests,
20 disposable DB suites and eight Chromium flows; no live release was performed.

The next #30 slice adds bounded nonpersistent order/lead/section preparation,
combined word-v1 reading estimates and explicit duplicate/classification/section/
publication-age warnings. Configurable edition targets have strict startup checks
and remain separate from article-length assessment fingerprints. See ADR 0028 and
docs/edition-composition.md. This is a model slice: no edition draft writes,
interface, automatic article publication or live release; #30/#31 stay open.

## Private edition draft persistence

PR #85 merged at 278fc597e6702853d2c52fc205ff5c2a62cf007f after Application
44182691419, Foundation/GADS 44182691298 and Deployment policy 44182691578 passed.

The next #30 slice persists explicit current-publication selections with live
editor sessions, edition/story fences, stable lock ordering, atomic replacement
and immutable private before/after history. Existing imported memberships retain
unknown fences; existing published editions remain immutable. Selection previews
use actual revision content/publication-event instants and an 8 MiB body bound.
See ADR 0029 and docs/edition-composition.md. Migration 19 changes private version/
audit data only and requires a compatible binary. Protected UI and transactional
edition publication remain #30/#31; no HTTP endpoint or live operation is added.

## Private edition workbench preparation

PR #86 merged at c1a1fb5917aaf03ebd284c92ccd1343fbe1d959e after Application
44187587185, Foundation/GADS 44187587134 and Deployment policy 44187587156 passed.
Final local evidence is 61 unit tests, 21 DB suites and eight Chromium flows,
including real legacy import with unknown original publication time.

The next #30 slice adds bounded live-session edition cards, current-publication
choices with retained selected identities, and nonpersistent own-input previews.
It distinguishes private/withdrawn/stale selections and actual versus unknown
publication metadata without refreshing captured fences or writing edition state.
See ADR 0030 and docs/edition-composition.md.

## Deep code review hardening, native edition UI (#30) and edition snapshots (#31)

A deep code review across Rust services, web/admin handlers, SQL migrations, the
transitional Next.js reader, and Docker/deploy scripts resolved:
- Live DB reauthorisation (`AuthService::reauthorise`) on all conflict/validation
  recovery paths; non-blocking Argon2id login without holding `FOR UPDATE` locks;
  read-only story head locks in `EditorialService` read methods.
- Accurate `X-Robots-Tag: noindex` and matched route logging on `/admin/*`, scoped
  4 MiB editor body limits, accurate `Allow` headers on 405 responses, repeatable-read
  public story snapshots, `IntakeService::with_policy`, origin/scheme/port checks in
  `allowed_article_url`, lock-order alignment in `register_link`, `strict_encoding` in
  `classify_draft`, `confirm_source` `origin_ids` preservation, `Config` `PgConnectOptions`
  target validation, `legacy` URL normalization, `Threads::inverse_preview` reassignment
  check, and `Preview::observe` so `Drafts::get` inspects legacy/retired-section editions.
- Migration 20 (`20_schema_hardening_and_indexes.sql`): blocks silent unpublication/deletion
  of published/withdrawn stories, sets `pg_temp` in `search_path` on `SECURITY DEFINER`
  functions, blocks publishing editions containing withdrawn stories, enforces HTTP(S)
  `terms_url` and clears `source_articles.body` on revocation, adds `BEFORE DELETE` guards
  on identity/fetch-history tables, tightens `capture_citation_origin`, and adds missing
  query/keyset indexes.
- Transitional frontend safety fixes (`safeExternalUrl`, `ILIKE` escaping, repeated `?q=`
  normalization, nullable `edition_date` handling, `activeThreads` dedup, encoded story
  links, removal of `?masthead=` spoofing) and Docker/deploy script fixes.

Completed #30 and #31 in the Rust application (see ADR 0031 and
`docs/edition-composition.md`):
- Protected `/admin/editions` board, draft creation, interactive nonpersistent composition
  form (`add`, `up`, `down`, `remove`, explicit per-row `refresh`, bounded `story_choices`
  paging, `preview`, fenced `save`) and private history.
- Publisher-only `Drafts::publish` and `POST /admin/editions/{id}/publish` with live
  locks, explicit confirmation for composition warnings, and immutable snapshot freezing.
- Public `/` and `/edition/{date}` repeatable-read snapshots with lead indicator, reading
  estimate, honest older-edition date label, correction overlays linking to current
  articles, and withdrawal slots exposing public withdrawal notices and 410 links.
- Documented lawful removal requests and retention exceptions.

Next remaining roadmap items: optional AI adapter (#32, disabled by default), explicit
translation workflow (#33), full Rust reader parity/templates/search/timelines (#34–#43),
and release/operational evidence (#44–#49). No live migration or deployment occurred.

## Optional AI drafting adapter (#32) and revision-aware translations (#33)

Implemented ADR 0032 (`docs/architecture/0032-ai-adapter-and-translations.md`),
`docs/ai-drafting.md`, `docs/translations.md`, and Migration 21
(`21_ai_drafting_and_translations.sql`):
- Optional AI drafting (`src/ai.rs`, `src/domain.rs`): remains disabled by default in
  `config/editorial.json`; enabling requires explicit provider, non-disabled data-sharing
  mode, daily request/cost ceilings, byte/time bounds, and credential env handle. Untrusted
  source inputs obey `usage_policy`; unknown fields, malformed output, and fabricated
  citations are rejected; accepted suggestions persist strictly as private unverified drafts
  (`kind = 'automated_summary'`, `state = 'draft'`, `review_state = 'draft'`). Verified
  with `FakeDraftingProvider` for transient failures, retries, cancellation, fabricated
  citations, prompt injection attempts, and daily budget exhaustion.
- Revision-aware translations (`src/translations.rs`, `src/repository.rs`,
  `src/web/admin/translations.rs`): manual draft creation (`Permission::Edit`) and
  publisher approval (`Permission::Publish`) without AI, claim-anchor consistency checks,
  automatic stale detection after story corrections, repeatable-read public resolution on
  `/story/{id}?lang=...` without revision mixing, partial-translation handling, unsupported
  locale fallback, and JS-free language switching. No live migration or release occurred.

## Rust newspaper design system, editions, stories and reader provenance (#34–#36)

Implemented Node-free Askama design system and enriched reader presentation (`src/theme.rs`,
`static/reader.css`, `templates/page.html`, `templates/article_body.html`,
`templates/citations.html`, `templates/claim_refs.html`, `src/repository.rs`, `src/web.rs`,
`docs/design-system.md`):
- Typed allowlisted presentation settings (`paper`, `density`, `font`) via env and query,
  embedded layered CSS at `/assets/reader.css` with WCAG AA contrast, light/dark/sepia/night
  themes, `clamp()` fluid typography, `66ch` measure, `:focus-visible`, reduced-motion,
  forced-colors, and print preview foundation under strict CSP (`style-src 'self'`).
- Length-aware broadsheet edition layout preserving exact editorial order, `À la une` lead
  prominence, section badges, standfirst/summary excerpts without duplication, per-entry
  reading estimates, batched source/origin counts and available languages (zero N+1 queries),
  adjacent edition prev/next navigation, honest stale-edition banners, and correction/withdrawal
  overlays.
- Accessible provenance and citation presentation with safe `http(s)` URL checks, bidirectional
  `:target`-highlighted claim ↔ citation links, clearly labeled non-factual uncertainty and
  disagreement blocks, and paginated public change history without leaking private actors/notes.

## Archive, indexed multilingual search and developing-story timelines (#37–#39, #24)

Implemented ADR 0033 (`docs/architecture/0033-archive-search-and-timelines.md`) and
Migration 22 (`22_indexed_multilingual_search.sql`):
- Stable `/archive` (#37): month/year French grouping in `publication_timezone`, date-range
  (`from`/`to`) and taxonomy `section` filters, keyset pagination (max 20), honest empty vs
  unavailable states, no fabricated gap dates.
- Indexed multilingual `/recherche` (#38, completing #24's shared taxonomy consumer): stored
  generated `tsvector` + GIN indexes on `story_revisions` and `translations` with explicit
  language dictionaries (`french`, `english`, `dutch`, `german`, `spanish`, `italian`,
  `portuguese`, `simple` fallback), deduplicated per story with distinct translation-match
  attribution, topic/geography/source/date/language filters, resilient `websearch_to_tsquery`,
  Askama-escaped plain-text snippets, and `EXPLAIN ANALYZE` verified on restricted public views.
- Developing-story timelines `/sujets`, `/sujets/{id}`, `/thread/{id}` (#39): deduplicated
  thread heads, 301 merged-alias redirects, batched edition/correction lookups distinguishing
  new developments, corrected developments, and unchanged republications, bounded pagination,
  and honest unknown-date display for historical/imported items.

## Accessibility, local preferences, syndication feeds and print layouts (#40–#43)

Implemented `src/syndication.rs`, `static/reader.js`, print/a11y updates in `static/reader.css`,
`templates/page.html`, and `src/web.rs`, documented in `docs/accessibility.md`,
`docs/reading-preferences.md`, `docs/syndication.md`, and `docs/print-layout.md`:
- Accessibility & French localisation (#40): WCAG 2.2 AA target controls, semantic landmarks,
  per-content `lang` tags, French dates/notices, keyboard/focus-visible/zoom/reduced-motion/
  forced-colors support, non-color status badges, and honest empty/404/410/503 states.
- Local reading preferences, bookmarks and resume (#41): progressive-enhancement `reader.js`
  under `script-src 'self'` (zero JS on admin), device-local `localStorage` only (zero network/
  tracking/accounts), revision-aware resume notices, withdrawn-story cleanup, and schema-validated
  JSON export/import.
- Syndication & discovery (#42): RSS 2.0 (`/feed.xml`), Atom 1.0 (`/atom.xml`) with configurable
  `NEWS_FEED_CONTENT_MODE`, bounded paginated sitemaps (`/sitemap.xml`, `/sitemap/editions/{p}.xml`,
  `/sitemap/stories/{p}.xml`), `/robots.txt`, and accurate kind-aware JSON-LD excluding drafts/withdrawn.
- Print layouts (#43): native `@layer print` supporting A4 and Letter (`?print=a4|letter` and
  print buttons), printing full source URLs and notices while hiding interactive chrome.

## Structured telemetry, truthful health checks (#44) and performance benchmarks (#45)

Implemented `src/telemetry.rs`, CLI probes (`--healthcheck`, `--healthcheck-worker`),
protected `/admin/status` and `/admin/metrics` (bounded-cardinality Prometheus exposition),
truthful `/health/ready` DB vs schema separation, content-hashed weak `ETag` / `304 Not Modified`
on public `200 OK` routes with immediate correction/withdrawal invalidation, and
`scripts/benchmark_rust.py`. Recorded real synthetic-corpus latency, concurrency (`175.8 req/s`
at 16 workers), ETag invalidation, probe, and `EXPLAIN ANALYZE` results in
`docs/operations/telemetry.md`, `docs/operations/performance.md`, and `docs/evidence/performance.md`.

## Canonical deployment path (#46, #5) and recovery/upgrade drills (#47)

Implemented ADR 0034 (`docs/architecture/0034-canonical-deployment-and-recovery.md`),
`docker/Dockerfile.world-news` (multi-stage locked Rust 1.91 build, non-root UID 10001,
CA certificates, built-in `--healthcheck`), `docker/docker-compose.rust.yml` (canonical
single-host Postgres 18 persistent-volume stack + opt-in `--profile worker`), archived
`k8s/README.md`, operational runbooks (`docs/operations/deployment.md`,
`docs/operations/backup-restore.md`, `docs/operations/upgrade-rollback.md`), and executable
`scripts/drill_recovery.py`. Verified Postgres 18 volume durability, pre-migration 503 guard,
`pg_dump -Fc` / `pg_restore --exit-on-error` integrity, restored HTTP serving, and Compose
manifest validation in `docs/evidence/recovery-drill.md`. No live deployment occurred.

## Complete publication parity, security boundaries & release QA (#48, #23)

Added `backend/news/tests/release_parity.rs` (wired into `scripts/test_database.py`) exercising
the full Jarvis-free, AI-free independent intake -> draft -> submit -> review -> publish ->
manual translation -> edition composition/publication -> public read across all routes ->
410 withdrawal journey alongside legacy archive import parity and security-boundary assertions.
Fixed a real SQL column bug discovered by this suite in `Operations::pipeline_metrics`
(`news.extraction_jobs` uses `GREATEST(created_at, available_at)`, not `updated_at`). Recorded
the GADS-aligned QA, license/secret scan, coverage limitations, and rollback references in
`docs/evidence/release-readiness.md`. Completes `#23`'s remaining independent edition acceptance
and `#48`; live cutover remains explicitly held.

## Authoritative Rust cutover preparation and legacy retirement (#49)

After recording parity and release-readiness evidence (`docs/evidence/release-readiness.md`),
retired the transitional Next.js application (`frontend/`), obsolete mock Rust crates
(`backend/api-gateway`, `backend/scraper`, `backend/ai-service`), legacy Dockerfiles
(`docker/Dockerfiles/`), legacy deployment/frontend scripts (`scripts/deploy.sh`,
`scripts/install-runner.sh`, `scripts/test_frontend.py`, `scripts/README-deploy*.md`), and
obsolete Kubernetes manifests (`k8s/*.yaml`, `k8s/notes.md`). Promoted
`docker/docker-compose.rust.yml` to canonical `docker/docker-compose.yml`, narrowed `Cargo.toml`
to `["backend/news"]`, updated `.github/workflows/checks.yml` (retaining exact
`release-guard.yml`), `scripts/check_foundation.py`, `README.md`, `gads/PROJECT.md`, and
`docs/operations/deployment.md`, and added `docs/operations/cutover-checklist.md` with exact
release/rollback commands and final backlog disposition (`#1`–`#49`). Live deployment,
database migration, Jarvis writer shutdown, and traffic switching remain explicitly held.
