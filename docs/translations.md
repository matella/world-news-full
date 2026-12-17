# Explicit translation status and revision-aware language variants (#33)

Translations are immutable records in `news.translations` tied strictly to a single
`source_revision_id`. Manual translation and review require no AI provider.

## Editorial workflow

1. **Create draft (`Permission::Edit`)**: `TranslationService::create_draft` or
   `POST /admin/editor/story/{id}/translations` saves a private `review_state = 'draft'` row
   for a target BCP-47 language distinct from the source revision's language. Claim anchors
   (`[claim:ID]`) in translated prose must exist in the linked source revision so citations stay
   consistent.
2. **Approve (`Permission::Publish`)**: `TranslationService::approve_draft` or
   `POST /admin/editor/story/{id}/translations/{tid}/approve` appends an immutable `number + 1`
   row with `review_state = 'reviewed'` and records private review provenance (`draft_actor_id`,
   `reviewed_by`, `review_note`, `source_revision_id`).
3. **Stale detection on correction**: when a story advances to a newer published revision, any
   translation tied to an older revision is automatically classified as **stale**.

## Public resolution and URL contract

- Canonical story URL: `/story/{id}`. Defaults to `default_language` (`fr`) when original or a
  current reviewed/legacy translation exists; otherwise displays the original language with an
  explicit notice.
- Explicit switch URL: `/story/{id}?lang={code}` (or `/story/{id}?revision={rev_id}&lang={code}`)
  using standard HTML links (`hreflang`) with zero mandatory JavaScript.
- **No revision mixing**: requesting a language whose only translation belongs to a superseded
  revision falls back to the current original revision with a stale-translation notice and a
  link to inspect the historical revision explicitly.
- **Partial legacy translations**: legacy imports with a translated headline and empty body
  retain the original body with a visible partial-translation notice.
- **Unsupported locale tags**: invalid `?lang=` parameters never fail with `500`; they fall
  back to the original language with an explicit notice.
