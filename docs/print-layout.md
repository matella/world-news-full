# Print-friendly articles and newspaper edition layouts (#43)

Browser print-to-PDF is supported natively via `@layer print` in `backend/news/static/reader.css`
without adding a server-side PDF rendering service.

## Features

- **A4 and Letter paper support**: defaults to `@page { size: A4; margin: 1.6cm; }` and
  switches to `@page letter-sheet { size: letter; margin: 0.65in; }` via `?print=letter`
  (works without JavaScript) or the progressive-enhancement `Imprimer (A4)` / `Imprimer (Letter)`
  controls on editions and story pages.
- **Content fidelity**: preserves headlines, edition/revision dates, correction/withdrawal
  notices, expanded `<details>` summary boxes, citations, and prints full external source URLs
  (`a[href^="http"]::after`) while hiding navigation bars, search/filter forms, preference
  panels, and pagination controls.
- **Layout safety**: resets to high-contrast black-on-white print tokens regardless of active
  dark/sepia theme, prevents clipped multi-column grids, avoids orphaned headings
  (`break-after: avoid`), avoids split cards/notices/citations (`break-inside: avoid`), and
  wraps long URLs (`overflow-wrap: anywhere`).
- **Policy compliance**: respects the selected `?lang=` and `?revision=` view and never prints
  private notes, drafts, or revoked source text.
