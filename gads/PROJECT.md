# World News project rules

Read `docs/architecture/current-state.md`, `docs/architecture/0001-rust-publishing.md`,
`docs/editorial-policy.md` and `docs/implementation-plan.md` for current versus target
behaviour. This project-owned file can change; do not hand-edit GADS-managed files.

## Stack and ownership

Current: Next.js reads Postgres; Rust gateway/scraper/AI are mocks. Target: Rust
Axum + SQLx/Postgres + Askama, one web application and optional worker. No required
Node, Jarvis or AI provider in the final app. The app owns migrations and publication.
Preserve IDs, source links, languages and archive data; imported schema is unknown
until inspected. Do not invent migrations from TypeScript casts.

Public reading is anonymous. Admin/writes require server-side authorisation.
Editorial services revalidate a live session/role inside each transaction; never
trust a caller-provided actor or a cached role for a privileged state transition.
Any revision change invalidates review. Future citation/length changes must also
invalidate the affected approval or create a new reviewable revision. Do not expose
a production publishing endpoint before citation/length/editor acceptance is met.
Intake/AI -> draft -> review -> publication. No automatic publication. Preserve
revision/provenance and transparent corrections. Configurable article budgets live
in `config/editorial.json`; do not pad or truncate to hit them. Treat feeds/text as
untrusted data. Do not conflate language, geography, outlet count and reporting origin.
Registry relationships are hints, never verified article origins. Unknown rights
must resolve to metadata/link-only behaviour even when a legacy policy claims more.
Use effective policies in future fetch/extraction/display paths; registry URL
syntax checks do not replace DNS/redirect/IP checks at actual fetch time. Preserve
captured source attribution and disable configuration instead of deleting history.
Use the shared SafeHttp policy for future extraction, not an unguarded new client.
Keep TLS verification, every-hop DNS/IP checks and byte/time bounds. No body/token/
URL payload logging, production private-address escape or ambient credential proxy.
Preserve normalization observations and original links; never use a headline or parser
ID as an article identity. Keep changed metadata for review without rewriting existing
articles. Configured origin links do not certify article origins.
Only extract within documented source storage rights and an origin-scoped SafeHttp
request; recheck rights/session/version after network work. Keep retained publisher
text separate from immutable provenance so revoked storage can remove the text.
Manual notes/original drafts are separately authored, never automatic text copies.
Persist metadata before advancing feed validators; fetch status is not publication
or whole-pipeline success. Do not add a startup polling loop before job/recovery gates.
Use separate worker DB authority, never a fabricated/permanent editor session.
Normalization jobs must fence writes and acknowledge success in the same transaction
as their content receipt. Preserve attempts/generations and audit manual replay.
The explicit normalization worker does not authorize fetch/extraction scheduling.
Machine extraction requires a one-hour publisher grant with current issuer/rights/
version/lease checks. Snapshot origin is human actor XOR worker job; never fabricate
a human actor or persist a session for machine work. Share source retry minimums.
Feed completion must hold a live attempt fence and atomically enqueue normalization
before cache advancement. Recover abandoned attempts explicitly; never reset leases
silently. Preserve Retry-After minimums and unknown historical holds across resume.
The combined worker is explicit, budgeted and capped; feed IDs are an exact bounded
JSON allowlist and extraction requires opt-in plus publisher grants. Interrupted
reports are partial observations, never pipeline health or publication success.

Private pipeline administration must use the editor pool and live service/session/
role/version checks. Keep lists bounded and source values escaped. Publisher retry/
pause/configuration actions never execute source HTTP or publish. Source text storage
removal requires a concrete versioned confirmation; manual notes/original drafts
remain distinct from retained publisher text. Do not widen public reader authority.

Reader Jarvis decoupling does not authorize a live writer stop. Preserve historical
legacy_jarvis provenance and article data; never relabel it as newly team-authored.
Follow docs/jarvis-handoff.md for inventory, exact release artifacts, authorization,
final reconciliation and single-writer/rollback gates. Independent edition-publication
acceptance remains blocked on its editorial/edition policies, not hyperlink removal.

Language never determines geographic relevance. Use config/taxonomy.json and the
shared Rust projection for classification/section consumers. Keep the transitional
generated JSON byte-identical (check_foundation enforces drift). Legacy mappings
are proposals; preserve raw payloads/frozen snapshots and explicit unknowns. Editor
classification changes create a versioned candidate, retain prose/citations/original
provenance and invalidate review; do not transfer old translation/review approval.

Threads are explicit primary subject identities, separate from multi-valued topics.
Never auto-merge legacy related IDs or similar titles. Curation requires a live
publisher, versions and reason; preserve before/after history and exact-state undo.
Keep unknown update times unknown, and reader heads/counts limited to public members.
Use the bounded public views/resolver and repeatable timeline snapshot, not private
tables or separate racing resolve/member reads. See docs/story-threads.md; editor/
reader consumers remain their own gates. Never delete identity/history for rollback.

Article bodies use plain bounded JSON blocks, never raw HTML authority. Preserve
explicit overview fields and original-language prose; suppress duplicate display
without rewriting stored content. Context/uncertainty and claim IDs must be explicit,
unique and validated. Do not infer them from legacy text or treat anchors as cited
facts. Share the escaped public/private body partial. Rich-block writes require
compatible reader/rollback images even without SQL migration; never flatten/delete
new blocks to accommodate an old binary. See docs/article-structure.md.

Article reporting-origin evidence is publisher-authored and article-specific;
registry links never certify it. Preserve sealed versioned assertions, private notes
and captured citation evidence; classification edits copy the exact origin versions.
Do not guess legacy anchors or turn outlet counts into independent-reporting counts.
Public views must exclude private evidence/actors. See docs/article-origins.md and
docs/citation-policy.md. Source packages belong to immutable revisions: source-only
changes clone prose/provenance and reset review; text edits never inherit sourcing
implicitly. Publication locks/rechecks evidence and requires explicit attribution,
covered factual anchors and public limits for single/uncertain-origin reporting.
Original methods need real human declarations/private evidence, never manufactured
external sources or automatic attestations. Preserve explicit historical lineage.
Public projections allowlist nested fields; do not serialize private packages.
Counts distinguish canonical documents, declared outlets and documented origins,
not truth or guaranteed independence. Workers receive no new curator authority;
word/editor web acceptance and live changes retain their explicit release gates.

Length is count-only guidance: never pad, truncate or rewrite prose to meet a range.
Use docs/article-length.md and word-v1: NFC applies only to count input, authored body
headings/prose count, overview/reference/interface text does not. Keep unsupported
language counts approximate and omit a misleading numeric reading-time estimate.
Use the validated application policy via EditorialService::with_policy; bundled
reference defaults do not replace configured publication policy. Assessments and
public override reasons belong to immutable revisions. Length-only edits retain
prose/sourcing/exact citation versions and reset review; prose changes do not inherit
exceptions. Recheck current policy/counts and required reasons at publication; no
reason rescues zero-word content. Public reasons are intentionally public, actor and
revision-change notes are not. Private counter/range forms use existing role/session/
version/CSRF/Origin checks. The complete manual workflow is documented in
docs/editorial-workflow.md (#29).

Private workbench reads use live sessions and bounded keyset pages; do not replace
missing revision data with successful empty content. Evidence proposals from a
same-story parent are unattached, never restored approval. Preserve captured origin
versions until an explicit refresh; omitted binding versions capture current state.
Text corrections retain original provenance and parent identity but replace sourcing
and length assessment. Genuine archive edits retain historical kind/import lineage;
never create a fake import or silently relabel an archive as new reporting. See
docs/editor-workbench.md and the completed manual article workflow in
docs/editorial-workflow.md (#29).

## Commands and evidence

| Purpose | Command from repository root |
| --- | --- |
| Foundation contract/GADS drift | `python3 scripts/check_foundation.py` |
| Full GADS audit | `python3 ../gads-source/scripts/repo_audit.py .` after pinned checkout |
| Transitional frontend | `cd frontend && npm ci && npm run typecheck && npm run lint && npm test && npm run build` (explicit DATABASE_URL required) |
| Current Rust skeleton | `cargo build --workspace --locked` |
| New Rust foundation | `cargo run -p world-news -- --check-config`, `cargo run -p world-news` (DATABASE_URL required; default port 3001) |
| Taxonomy / sections | `NEWS_TAXONOMY_CONFIG` optional bounded Rust policy; see docs/taxonomy.md; offline import reports proposed mappings only |
| Protected pipeline UI | `/admin/pipeline` and source/feed/article/job forms; see docs/pipeline-admin.md; `WORLDNEWS_BROWSER_CHECK=1 python3 scripts/test_database.py` adds real Chromium workflow |
| Bounded intake orchestration | `world-news --work-intake-once`; default no feed HTTP/extraction; typed allowlist/caps/budget in docs/intake-worker.md |
| Explicit selected feed / recovery | `world-news --poll-feed-once ID` (can fetch) / `world-news --recover-feed-leases-once` (no HTTP); see docs/feed-recovery.md; no startup scheduler |
| Explicit normalization worker | `world-news --work-normalization-once` with an isolated worker DATABASE_URL; see docs/normalization-jobs.md; no startup scheduler |
| Rust process smoke test | `python3 scripts/test_rust_runtime.py` after cargo build |
| Owned schema integration | `python3 scripts/test_database.py` (creates a disposable local DB; regular cargo test deliberately ignores this opt-in suite) |
| Explicit schema change | `cargo run -p world-news -- --migrate` with authorised migration-owner DATABASE_URL; never run against live data without its release plan |
| Offline import plan | `cargo run -p world-news -- --import-legacy FILE --dry-run`; no DB URL/network; review JSON report and exit 2 quarantine |
| Staging import apply | `cargo run -p world-news -- --import-legacy FILE --apply` after migration; no live data without the explicit cutover/backup plan |
| Staging local account bootstrap | `world-news --create-admin USER editor\|publisher` with authorised operator DB URL and password stdin; see docs/admin-auth.md; never automatic/live provisioning |
| Staging account revocation | `world-news --disable-admin USER` with authorised operator DB URL; disables identity and all its sessions |
| Rust checks | `cargo test --workspace --locked`, `cargo fmt --all -- --check`, `cargo clippy --workspace --locked --all-targets -- -D warnings` |
| Persistence drill | `python3 scripts/test_persistence.py` (disposable Docker only) |
| Frontend integration | `python3 scripts/test_frontend.py` after build; optional `WORLDNEWS_BROWSER_CHECK=1` uses installed Playwright/Chromium |
| Narrow secret-pattern guard | `python3 scripts/check_secrets.py` (does not scan history or prove absence of secrets) |

Update these commands as implementation lands. Never report planned checks as
passed. Use synthetic fixtures and disposable databases. Separate unit/build checks
from complete publishing/browser/recovery evidence. Scoped PRs must link issues,
acceptance criteria, commands/results, limitations and rollback implications.

## Agent adapters

Codex reads AGENTS.md, then this file explicitly; CLAUDE.md imports apply to Claude
Code. `.claude/settings.json` configures the installed guard and rendered roles.
Claude's guard does not protect Codex; each runtime's sandbox/approval settings
remain authoritative. Roles are available, not a requirement to spawn agents.
Document runtime tests honestly: installed files and unit tests do not prove live
agent instruction discovery/enforcement. See `docs/gads-adoption.md`.

## Authorised work and release boundary

The owner requested execution of roadmap #1. Scoped source edits, dependencies,
local tests, commits, feature-branch pushes, PRs and issue progress updates are in
scope. The owner explicitly authorised merging validated PRs and progressively
closing completed issues. PR #72 retired both push-deployment workflows before
#50–#71 merged; see docs/operations/code-integration.md. Merge scoped PRs into main
with passing relevant checks and expected head SHAs, then close only completed
acceptance criteria. Source integration does not authorise a live release. Keep
the manual release hold until #46–#49 and concrete environment approval are met.
Do not stop a live
Jarvis writer, switch traffic, deploy, publish packages/images, modify live secrets,
copy production records, incur provider costs or delete production data without
explicit action/environment-specific authorisation. Prepare and verify locally
first; approvals must concern concrete changes, not speculative future work.

## Private article authoring

Use docs/editor-authoring.md and ADR 0021. Preview/add are nonpersistent; save is a
private versioned candidate. Preserve submitted text, stable claim IDs and genuine
historical lineage; require explicit deletion. Text changes do not inherit source
packages or length exceptions. Scope the larger body bound to editor paths, reject
malformed form encoding and reauthorise conflict recovery. Body authoring remains
private; use the separate completed #29 workflow for review and publication.

## Private source selection

Follow docs/editor-sources.md and ADR 0022. Parent proposals remain unattached until
explicit source-only revision save. Preserve actual frozen proof versions; changing
a document requires explicit current capture. Never manufacture human methods or
infer proof from metadata. Separate public attribution/limits from private notes.
Bound document/claim choices while retaining current selections, reject stale saves
and preserve submitted recovery input. Source forms cannot bypass the manual
publication checks; use the completed #29 workflow and publisher origin/thread controls.

## Article-origin controls

Follow ADR 0023 and docs/article-origins.md. Current evidence is the real sealed
article pointer/version, not a registry inference or newest visible history row.
Publisher-only assertions require fresh private justification, exact versions and
live role/CSRF/Origin checks. Choice paging is nonpersistent; stale/invalid saves
preserve private input only after reauthorisation. Never copy old private notes
into automatic human attestations, refresh existing citations implicitly or expose
private proof/actors through reader views. Registry/thread administration and full
publication controls are integrated under #29; this screen does not publish articles.

## Origin registry administration

Use docs/source-registry.md and ADR 0024. Registry identity/configuration is never
article proof. Existing origin ID/name/source association cannot be rewritten;
availability and private notes use live publisher/version checks and immutable
audit. Preserve both historical raw-row and typed-record audit formats in private
reads; never expose notes/actors as public DTOs. Retire configuration instead of
deleting identity/history. Strict bounded forms preserve validation/stale input
only after reauthorisation. Keep leading textarea newlines and distinguish an
input’s prepared proof version from the latest stored version. No live grants are
authorised by test fixture grants or source merges. The #29 manual workflow has
its recorded acceptance; edition UI/publication #30/#31 remain separate gates.

## Private thread workbench and unknown instants

Follow ADR 0025 and docs/story-threads.md. Thread cards/story choices/inverse previews
are live-session private preparation; all-member counts and unpublished metadata
must not enter public DTOs. Missing revision metadata stays explicitly incomplete,
never fabricated ready content. Inverse eligibility is only a read observation;
undo always rechecks exact states/versions transactionally. MemberInput.update_at
Some is known at microsecond precision, None is explicitly unknown. Future forms
must require a known/unknown decision. Never manufacture dates from added_at,
publication/feed/request times or undo. Preserve bookkeeping and monotonic history.
The #29 curation/manual publication acceptance is recorded in its workflow evidence.

## Human thread curation

Use docs/story-threads.md and ADR 0026. Private forms call Threads services only;
never write graph tables directly or infer subjects from titles/legacy hints. Live
publisher/version/reason/CSRF/Origin fences apply to every mutation. Require an
explicit known/unknown instant and preserve bookkeeping. Lookup/paging/merge
preparation are nonpersistent; final merge checks both prepared identities/versions.
Inverse forms accept recorded fences, never caller snapshots/ready flags, and undo
rechecks exact states. Preserve submitted recovery input without advancing fences.
Private aliases/history remain inspectable; old identity/audit data is never deleted.
Article publication/correction/withdrawal uses the completed manual workflow (#29),
separately from thread changes.

## Manual editorial publication

Integration checkpoint: #77–#84 are merged and #29 is closed after its complete
recorded author/review/publish/correct/withdraw acceptance. This is source integration,
not a live release. Keep all domain/access checks below and the manual release hold.

Use docs/editorial-workflow.md and ADR 0027. Complete source/length/editor acceptance
must pass before merging the article workflow. Native transitions call the existing
service with live role/session/version/revision/CSRF/Origin checks; read-time
readiness never authorises writes. Review notes/actors stay private; publication,
correction and withdrawal reasons are intentionally public. Preserve immutable
history, pending private candidates and edition revision pointers. A withdrawn
article returns 410 with notices and no article body, including old revision URLs.
Migration 18 retains public-notice columns/grants and adds initial publication
reasons; schema-17 binaries refuse it. Do not deploy an incompatible rollback or
apply live migrations without the concrete approved release plan. Edition
composition, translation and reader parity remain separately tracked gates.

## Edition composition observations

Use ADR 0028 and docs/edition-composition.md. Preparation preserves explicit order,
lead and configured section choices; counts/warnings never grant publication
permission. Use actual immutable article format/nature and citation projections,
never origin-count ranking or invented relevance/balance scores. Aggregate body
counts and round once; withhold numeric whole-edition estimates when any language
count is approximate. Unknown publication instants remain unknown, and publication
age is not factual freshness. Edition guidance must not change article-length
assessment fingerprints. Protected composition forms, transactional publication
and historical removal policies remain #30/#31 gates. No model call publishes.

## Versioned private edition drafts

Follow ADR 0029 and docs/edition-composition.md. Draft saves select current actual
publications and never publish private articles or editions implicitly. Recheck
live session, edition/story versions and exact publication pointers; lock stories
in stable order. Atomically retain membership/order, next version and immutable
private before/after audit. Preserve unknown import fences and original identity;
never reset published snapshots or silently refresh a stale selection. Keep
previews bounded by entry count and aggregate body bytes before decoding. Schema
19 requires a matching binary even with unchanged public views/grants; no live
migration or grant follows from test fixtures. #30/#31 UI/publication gates remain.

Edition publication-age observations must exclude `imported` event timestamps:
they record import bookkeeping. An import-only revision retains an unknown
original publication instant; do not turn a fresh import into fresh coverage.

## Private edition navigation and preparation

Follow ADR 0030 and ADR 0031. Bound edition cards and current-publication choices; retain
selected private/withdrawn identities with explicit unknown fields. Current choice metadata
never overwrites prepared revision/version fences or invents a public candidate.
Nonpersistent preview validates revision ownership and keeps duplicate/stale own
input visible without business-data writes. Final save rechecks live session and
all publication/version constraints. Use actual taxonomy/format/nature and exclude
import clocks from original publication age. `/admin/editions` and `/admin/editions/{id}`
provide protected native composition with explicit per-row refresh and live
`AuthService::reauthorise` conflict recovery; `POST /admin/editions/{id}/publish` requires
live `Permission::Publish`, rejects empty/duplicate/missing-lead/stale/withdrawn entries,
requires explicit `confirm_warnings=yes` for composition warnings, and freezes immutable
snapshots. Public `/` and `/edition/{date}` use repeatable-read restricted views showing
explicit order, lead marker, reading estimate, correction overlays, and withdrawal notices
without exposing prose. Schema 20 hardens triggers, `SECURITY DEFINER` search paths,
delete guards, and indexes and requires a matching binary; no live release occurred.

## Optional AI drafting and revision-aware translations

Follow ADR 0032, `docs/ai-drafting.md`, and `docs/translations.md`. AI drafting stays
disabled by default (`ai_drafting_enabled: false`); manual intake/editing/translation/
publication never require an AI provider or credentials. Enabled AI drafting requires
explicit provider, data-sharing mode, daily cost/request/byte/time bounds, and credential
handle; suggestions persist strictly as private unverified drafts (`automated_summary`) and
reject fabricated citations or unknown fields. Translations are immutably bound to one
`source_revision_id` with claim-anchor consistency; story corrections automatically mark
prior translations stale and never mix revisions. Public `/story/{id}?lang=` resolves
variants inside the repeatable-read story snapshot with JS-free switcher links and honest
untranslated/stale/unsupported-locale notices. Schema 21 requires a matching binary.
