# Accessibility, French localisation and reader states (#40)

Target standard: **WCAG 2.2 Level AA**. Automated checks catch structural regressions but do
not prove complete accessibility compliance; manual keyboard, zoom, and assistive-technology
spot checks remain part of release verification (#48).

## Implemented accessibility & localisation controls

- **Language & localisation**: `<html lang="fr">` on all French UI chrome; per-article and
  per-card `lang="..."` tags matching the actual displayed content language; French month/date
  formatting (`french_date`, `french_month`), explicit publication timezone labels, and
  explicit French translation/fallback status notices.
- **Landmarks, headings, skip link & focus**: single `<main id="contenu" tabindex="-1">`,
  `<header>`, named `<nav aria-label="...">` with `aria-current="page"`, `<footer>`,
  `.skip-link` (`Aller au contenu`), sequential heading levels (`h1` → `h2` → `h3`),
  high-contrast `:focus-visible` (`3px solid`, `3px` offset), and `:target` highlight for
  citation jumps.
- **Forms & status regions**: explicit `<label for>` associations on archive, search, topics,
  and preference controls; `role="status"` / `aria-live="polite"` for status updates; `role="alert"`
  on validation errors.
- **Contrast, reflow, zoom & motion**: WCAG AA contrast across `cream`, `white`, `sepia`,
  `night`, and system dark mode; `clamp()` headings capped below 2.5× min so 200% browser zoom
  works without loss; 320px responsive reflow without horizontal scroll; `prefers-reduced-motion: reduce`;
  `forced-colors: active`; coarse-pointer minimum target sizing.
- **Honest error & non-color status states**: explicit text labels and badges for stale
  editions, empty archives, search empty states, `404` missing resources, `410 Gone` withdrawn
  articles (showing public notices without prose), and `503 Service Unavailable` outages. No
  JavaScript or account is required for reading.
