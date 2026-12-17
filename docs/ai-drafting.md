# Optional AI drafting adapter (#32)

AI drafting is **disabled by default** (`"ai_drafting_enabled": false` in `config/editorial.json`).
All manual intake, editing, review, translation, edition composition, and publication paths work
without any AI provider, API key, or network egress.

## Activation requirements

Before an operator enables optional AI drafting in a custom `NEWS_EDITORIAL_CONFIG` file, all
of the following must be explicitly configured and validated at startup:

- `ai_drafting_enabled: true` (while `publication_mode` remains `"manual"` and
  `automatic_publication_enabled` remains `false` — automatic publication is permanently rejected).
- `ai_drafting.provider`: explicit adapter identifier (never `"none"`).
- `ai_drafting.data_sharing_mode`: either `"metadata_only"` (only titles/URLs/source names; no
  article body leaves the host) or `"licensed_and_original_only"` (still strips `metadata_only`
  source text).
- Positive bounded limits: `max_requests_per_day`, `max_cost_cents_per_day`, `max_input_bytes`,
  `max_output_bytes`, and `timeout_seconds` (`1..=120`).
- `ai_drafting.credential_env`: uppercase environment variable name for non-local providers.
  Credentials are never embedded in JSON config or logged.

## Safety and provenance boundaries

- **Untrusted source input:** source metadata and text are hashed (`SHA-256`) and treated as
  untrusted data. Provider output is parsed with `#[serde(deny_unknown_fields)]`, rejecting any
  injected `publish` or `verified` properties.
- **Citation grounding:** every suggested citation must match an input `source_article_id` and
  a `claim_id` present in the suggested `ContentBlock` body. Fabricated citations fail the job
  with `error_code = "fabricated_citation"`.
- **Draft-only persistence:** accepted output creates a private story in `state = 'draft'`,
  `review_state = 'draft'`, `kind = 'automated_summary'`, with provenance recording
  `provider`, `model`, `job_id`, `input_source_ids`, `input_hash`, `verified: false`, and
  `requires_human_review: true`. Uncited claims mark the job `partial` with explicit warnings.
- **Lifecycle controls:** `cancel_job` and `retry_job` revalidate the live editorial session,
  enforce `attempts <= max_attempts`, and preserve immutable job records.
