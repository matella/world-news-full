# Syndication feeds, sitemaps and discovery metadata (#42)

All discovery endpoints read exclusively from restricted public database views
(`public_stories`, `public_editions`, `public_edition_entries`, `public_citations`). Drafts,
withdrawn articles, admin routes, search results, and error pages are excluded.

## Endpoints and configuration

- `GET /feed.xml` (`application/rss+xml; charset=utf-8`): RSS 2.0 feed of up to 50 recent
  published stories with stable permalinks (`<guid isPermaLink="true">`), RFC-2822 timestamps,
  and cited source attribution.
- `GET /atom.xml` (`application/atom+xml; charset=utf-8`): Atom 1.0 feed with RFC-3339
  timestamps, stable `<id>`, and attribution.
- `NEWS_FEED_CONTENT_MODE=excerpt|full` (default: `excerpt`): controls whether feed entries
  carry a plain-text excerpt or full authored body text (never unlicensed/revoked source text).
- `GET /sitemap.xml`: bounded sitemap index pointing to paginated `/sitemap/editions/{page}.xml`
  and `/sitemap/stories/{page}.xml` shards (max 500 URLs per shard, max 200 shards).
- `GET /robots.txt`: allows public browsing, disallows `/admin` and `/recherche`, and declares
  the canonical `Sitemap:` URL.
- **Structured metadata**: published story pages emit escaped JSON-LD (`</` escaped to `<\/`)
  distinguishing `NewsArticle` (`reporting`), `AnalysisNewsArticle` (`analysis`),
  `OpinionNewsArticle` (`opinion`), and `Article` (`legacy_summary`, `legacy_synthesis`,
  `automated_summary`), plus canonical URL, meta description, OpenGraph, and RSS/Atom alternate
  discovery links.
