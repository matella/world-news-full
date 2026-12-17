# Rust newspaper design system and reader templates (#34, #35, #36)

All public pages render server-side via Askama templates (`backend/news/templates/`) and a
single embedded stylesheet (`backend/news/static/reader.css`, served at `GET /assets/reader.css`)
with **zero Node.js build or runtime dependency**.

## Presentation tokens and theme allowlisting

- Server defaults: optional `NEWS_PAPER` (`cream` | `white` | `sepia` | `night`),
  `NEWS_DENSITY` (`compact` | `comfortable` | `spacious`), and `NEWS_FONT`
  (`editorial` | `serif` | `sans`), parsed in `src/theme.rs`.
- Reader overrides: `?paper=`, `?density=`, and `?font=` are strictly allowlisted; unknown
  or untrusted inputs are ignored and never reflected into HTML or CSS.
- Masthead identity comes strictly from `NEWS_MASTHEAD` / `Config::masthead` (no query override).
- Content-Security-Policy remains `default-src 'none'; style-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'`.

## Accessibility and layout guarantees

- Layered CSS (`@layer base, tokens, layout, components, utilities, print;`) with
  `<meta name="color-scheme" content="light dark">` and `:root { color-scheme: light dark; }`.
- Responsive fluid headings (`clamp()`, capped well below 2.5× minimum for WCAG 1.4.4 200% zoom),
  `max-inline-size: 66ch` article reading measure, `text-wrap: balance` on headings,
  `text-wrap: pretty` on body prose, and `overflow-wrap: anywhere` on external URLs.
- Semantic landmarks (`<header>`, `<nav>` with `aria-current="page"`, `<main id="contenu" tabindex="-1">`,
  `<article lang="...">`, `<footer>`), skip link (`Aller au contenu`), high-contrast `:focus-visible`
  outlines (`3px solid`, `3px` offset), `prefers-reduced-motion: reduce`, `forced-colors: active`,
  and coarse-pointer target sizing.
- Bidirectional claim ↔ citation links (`[N]` → `#reference-N` → `#claim-ID`) highlighted via
  `:target`, safe `http(s)` URL validation (`safe_source_url`), clearly labeled non-factual
  uncertainty/disagreement callouts, and public correction/withdrawal history without leaking
  private notes or editor identities.
