//! RSS 2.0, Atom 1.0, bounded Sitemap index, robots.txt and JSON-LD metadata (#42).
//!
//! Reads ONLY restricted public views (`public_stories`, `public_editions`,
//! `public_edition_entries`, `public_citations`, `public_translations`). Drafts, withdrawn
//! stories, admin routes, search results, and error pages are strictly excluded.

use crate::{
    content::{ArticleKind, ContentBlock, Revision, valid_id},
    error::AppError,
    search::build_plain_snippet,
};
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::{PgPool, types::Json};
use url::Url;

pub const FEED_LIMIT: i64 = 50;
pub const SITEMAP_PAGE_SIZE: i64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedContentMode {
    Excerpt,
    Full,
}
impl FeedContentMode {
    pub fn from_env_value(value: Option<&str>) -> Result<Self, &'static str> {
        match value
            .unwrap_or("excerpt")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "excerpt" => Ok(Self::Excerpt),
            "full" => Ok(Self::Full),
            _ => Err("NEWS_FEED_CONTENT_MODE must be excerpt or full"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FeedStory {
    pub id: String,
    pub revision_id: String,
    pub title: String,
    pub standfirst: Option<String>,
    pub summary: Option<String>,
    pub body: Vec<ContentBlock>,
    pub language: String,
    pub kind: ArticleKind,
    pub updated_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub edition_date: Option<NaiveDate>,
    pub sources: Vec<String>,
}

pub fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\n' | '\r' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

fn origin(public_url: &Url) -> &str {
    public_url.as_str().trim_end_matches('/')
}

fn story_url(public_url: &Url, id: &str) -> String {
    let mut encoded = String::with_capacity(id.len());
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{:02X}", b));
        }
    }
    format!("{}/story/{encoded}", origin(public_url))
}

fn plain_body_text(story: &FeedStory, mode: FeedContentMode) -> String {
    match mode {
        FeedContentMode::Excerpt => build_plain_snippet(
            story.standfirst.as_deref(),
            story.summary.as_deref(),
            &story.body,
            None,
        ),
        FeedContentMode::Full => {
            let mut parts = Vec::new();
            if let Some(s) = story
                .standfirst
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                parts.push(s);
            }
            for block in &story.body {
                for text in block.texts() {
                    let t = text.trim();
                    if !t.is_empty() {
                        parts.push(t);
                    }
                }
            }
            parts.join("\n\n")
        }
    }
}

pub async fn recent_published_stories(
    pool: &PgPool,
    timezone: &str,
) -> Result<Vec<FeedStory>, AppError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: String,
        revision_id: String,
        title: String,
        standfirst: Option<String>,
        summary: Option<String>,
        body: Json<Vec<ContentBlock>>,
        language: String,
        kind: String,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
        edition_date: Option<NaiveDate>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.id, s.revision_id, s.title, s.standfirst, s.summary, s.body, s.language, \
                s.kind, s.created_at, s.updated_at, \
                (SELECT MAX(e.edition_date) FROM news.public_edition_entries ee \
                 JOIN news.public_editions e ON e.id = ee.edition_id \
                 WHERE ee.story_id = s.id AND NOT ee.withdrawn AND e.publication_timezone = $1) AS edition_date \
         FROM news.public_stories s \
         ORDER BY s.updated_at DESC, s.id ASC LIMIT $2",
    )
    .bind(timezone)
    .bind(FEED_LIMIT)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::database("feed_stories", e))?;

    let rev_ids: Vec<String> = rows.iter().map(|r| r.revision_id.clone()).collect();
    let mut source_map: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    if !rev_ids.is_empty() {
        let src_rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT DISTINCT revision_id, source_name FROM news.public_citations \
             WHERE revision_id = ANY($1) ORDER BY revision_id, source_name",
        )
        .bind(&rev_ids)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::database("feed_sources", e))?;
        for (rev, name) in src_rows {
            source_map.entry(rev).or_default().push(name);
        }
    }

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if !valid_id(&row.id) || !valid_id(&row.revision_id) {
            return Err(AppError::InvalidData);
        }
        let kind: ArticleKind = serde_json::from_value(serde_json::Value::String(row.kind))
            .map_err(|_| AppError::InvalidData)?;
        let sources = source_map.remove(&row.revision_id).unwrap_or_default();
        out.push(FeedStory {
            id: row.id,
            revision_id: row.revision_id,
            title: row.title,
            standfirst: row.standfirst,
            summary: row.summary,
            body: row.body.0,
            language: row.language,
            kind,
            updated_at: row.updated_at,
            created_at: row.created_at,
            edition_date: row.edition_date,
            sources,
        });
    }
    Ok(out)
}

pub fn render_rss(
    masthead: &str,
    public_url: &Url,
    stories: &[FeedStory],
    mode: FeedContentMode,
) -> String {
    let base = origin(public_url);
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n<channel>\n",
    );
    xml.push_str(&format!("<title>{}</title>\n", xml_escape(masthead)));
    xml.push_str(&format!("<link>{}/</link>\n", xml_escape(base)));
    xml.push_str(&format!(
        "<atom:link href=\"{}/feed.xml\" rel=\"self\" type=\"application/rss+xml\"/>\n",
        xml_escape(base)
    ));
    xml.push_str("<description>Éditions et articles publiés manuellement.</description>\n");
    xml.push_str("<language>fr</language>\n");
    for story in stories {
        let link = story_url(public_url, &story.id);
        let mut desc = plain_body_text(story, mode);
        if !story.sources.is_empty() {
            desc.push_str(" — Sources citées : ");
            desc.push_str(&story.sources.join(", "));
        }
        xml.push_str("<item>\n");
        xml.push_str(&format!("  <title>{}</title>\n", xml_escape(&story.title)));
        xml.push_str(&format!("  <link>{}</link>\n", xml_escape(&link)));
        xml.push_str(&format!(
            "  <guid isPermaLink=\"true\">{}</guid>\n",
            xml_escape(&link)
        ));
        xml.push_str(&format!(
            "  <pubDate>{}</pubDate>\n",
            xml_escape(&story.updated_at.to_rfc2822())
        ));
        xml.push_str(&format!(
            "  <description>{}</description>\n",
            xml_escape(&desc)
        ));
        xml.push_str("</item>\n");
    }
    xml.push_str("</channel>\n</rss>\n");
    xml
}

pub fn render_atom(
    masthead: &str,
    public_url: &Url,
    stories: &[FeedStory],
    mode: FeedContentMode,
) -> String {
    let base = origin(public_url);
    let updated = stories
        .first()
        .map(|s| s.updated_at.to_rfc3339())
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".into());
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <feed xmlns=\"http://www.w3.org/2005/Atom\" xml:lang=\"fr\">\n",
    );
    xml.push_str(&format!("  <id>{}/atom.xml</id>\n", xml_escape(base)));
    xml.push_str(&format!("  <title>{}</title>\n", xml_escape(masthead)));
    xml.push_str(&format!("  <updated>{}</updated>\n", xml_escape(&updated)));
    xml.push_str(&format!(
        "  <link href=\"{}/atom.xml\" rel=\"self\" type=\"application/atom+xml\"/>\n",
        xml_escape(base)
    ));
    xml.push_str(&format!(
        "  <link href=\"{}/\" rel=\"alternate\" type=\"text/html\"/>\n",
        xml_escape(base)
    ));
    xml.push_str(&format!(
        "  <author><name>{}</name></author>\n",
        xml_escape(masthead)
    ));
    for story in stories {
        let link = story_url(public_url, &story.id);
        let mut summary = plain_body_text(story, mode);
        if !story.sources.is_empty() {
            summary.push_str(" — Sources citées : ");
            summary.push_str(&story.sources.join(", "));
        }
        xml.push_str("  <entry>\n");
        xml.push_str(&format!("    <id>{}</id>\n", xml_escape(&link)));
        xml.push_str(&format!(
            "    <title>{}</title>\n",
            xml_escape(&story.title)
        ));
        xml.push_str(&format!(
            "    <link href=\"{}\" rel=\"alternate\" type=\"text/html\"/>\n",
            xml_escape(&link)
        ));
        xml.push_str(&format!(
            "    <updated>{}</updated>\n",
            xml_escape(&story.updated_at.to_rfc3339())
        ));
        xml.push_str(&format!(
            "    <summary type=\"text\">{}</summary>\n",
            xml_escape(&summary)
        ));
        xml.push_str("  </entry>\n");
    }
    xml.push_str("</feed>\n");
    xml
}

pub async fn render_sitemap_index(
    pool: &PgPool,
    public_url: &Url,
    timezone: &str,
) -> Result<String, AppError> {
    let edition_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM news.public_editions WHERE publication_timezone = $1",
    )
    .bind(timezone)
    .fetch_one(pool)
    .await
    .map_err(|e| AppError::database("sitemap_editions_count", e))?;
    let story_count: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM news.public_stories")
        .fetch_one(pool)
        .await
        .map_err(|e| AppError::database("sitemap_stories_count", e))?;

    let ed_pages = ((edition_count + SITEMAP_PAGE_SIZE - 1) / SITEMAP_PAGE_SIZE).clamp(1, 200);
    let st_pages = ((story_count + SITEMAP_PAGE_SIZE - 1) / SITEMAP_PAGE_SIZE).clamp(1, 200);
    let base = origin(public_url);
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <sitemapindex xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for p in 1..=ed_pages {
        xml.push_str(&format!(
            "  <sitemap><loc>{}/sitemap/editions/{p}.xml</loc></sitemap>\n",
            xml_escape(base)
        ));
    }
    for p in 1..=st_pages {
        xml.push_str(&format!(
            "  <sitemap><loc>{}/sitemap/stories/{p}.xml</loc></sitemap>\n",
            xml_escape(base)
        ));
    }
    xml.push_str("</sitemapindex>\n");
    Ok(xml)
}

pub async fn render_editions_sitemap(
    pool: &PgPool,
    public_url: &Url,
    timezone: &str,
    page: i64,
) -> Result<String, AppError> {
    if !(1..=200).contains(&page) {
        return Err(AppError::NotFound);
    }
    let offset = (page - 1) * SITEMAP_PAGE_SIZE;
    let rows: Vec<(NaiveDate, DateTime<Utc>)> = sqlx::query_as(
        "SELECT edition_date, published_at FROM news.public_editions \
         WHERE publication_timezone = $1 \
         ORDER BY edition_date DESC, id DESC LIMIT $2 OFFSET $3",
    )
    .bind(timezone)
    .bind(SITEMAP_PAGE_SIZE)
    .bind(offset)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::database("sitemap_editions", e))?;
    let base = origin(public_url);
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    if page == 1 {
        for static_path in ["/", "/archive", "/sujets"] {
            xml.push_str(&format!(
                "  <url><loc>{}{static_path}</loc></url>\n",
                xml_escape(base)
            ));
        }
    }
    for (day, published_at) in rows {
        xml.push_str(&format!(
            "  <url><loc>{}/edition/{day}</loc><lastmod>{}</lastmod></url>\n",
            xml_escape(base),
            xml_escape(&published_at.to_rfc3339())
        ));
    }
    xml.push_str("</urlset>\n");
    Ok(xml)
}

pub async fn render_stories_sitemap(
    pool: &PgPool,
    public_url: &Url,
    page: i64,
) -> Result<String, AppError> {
    if !(1..=200).contains(&page) {
        return Err(AppError::NotFound);
    }
    let offset = (page - 1) * SITEMAP_PAGE_SIZE;
    let rows: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, updated_at FROM news.public_stories \
         ORDER BY updated_at DESC, id ASC LIMIT $1 OFFSET $2",
    )
    .bind(SITEMAP_PAGE_SIZE)
    .bind(offset)
    .fetch_all(pool)
    .await
    .map_err(|e| AppError::database("sitemap_stories", e))?;
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for (id, updated_at) in rows {
        if !valid_id(&id) {
            return Err(AppError::InvalidData);
        }
        let loc = story_url(public_url, &id);
        xml.push_str(&format!(
            "  <url><loc>{}</loc><lastmod>{}</lastmod></url>\n",
            xml_escape(&loc),
            xml_escape(&updated_at.to_rfc3339())
        ));
    }
    xml.push_str("</urlset>\n");
    Ok(xml)
}

pub fn render_robots_txt(public_url: &Url) -> String {
    format!(
        "User-agent: *\nAllow: /\nDisallow: /admin\nDisallow: /recherche\nSitemap: {}/sitemap.xml\n",
        origin(public_url)
    )
}

/// Safe JSON-LD structured article metadata that accurately distinguishes reporting, analysis,
/// opinion, and legacy/automated summaries without ever mislabeling imported or AI drafts.
pub fn article_json_ld(
    masthead: &str,
    canonical: &str,
    revision: &Revision,
    description: &str,
) -> String {
    let schema_type = match revision.kind {
        ArticleKind::Reporting => "NewsArticle",
        ArticleKind::Analysis => "AnalysisNewsArticle",
        ArticleKind::Opinion => "OpinionNewsArticle",
        ArticleKind::AutomatedSummary
        | ArticleKind::LegacySummary
        | ArticleKind::LegacySynthesis => "Article",
    };
    let doc = serde_json::json!({
        "@context": "https://schema.org",
        "@type": schema_type,
        "headline": revision.title,
        "inLanguage": revision.language,
        "dateModified": revision.created_at.to_rfc3339(),
        "mainEntityOfPage": canonical,
        "description": description,
        "publisher": {
            "@type": "Organization",
            "name": masthead
        }
    });
    // Escape HTML-significant characters as JSON Unicode escapes to prevent HTML/script breakout.
    doc.to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::ArticleFormat;

    #[test]
    fn escapes_xml_and_json_ld_and_distinguishes_article_kinds() {
        let url = Url::parse("https://news.invalid").unwrap();
        let story = FeedStory {
            id: "st-1".into(),
            revision_id: "rev-1".into(),
            title: "Titre <script>&\"'".into(),
            standfirst: Some("Chapô sûr.".into()),
            summary: None,
            body: vec![ContentBlock::Paragraph {
                text: "Corps de l’article.".into(),
            }],
            language: "fr".into(),
            kind: ArticleKind::LegacySummary,
            updated_at: Utc::now(),
            created_at: Utc::now(),
            edition_date: None,
            sources: vec!["Agence <Test>".into()],
        };
        let rss = render_rss(
            "World Brief",
            &url,
            std::slice::from_ref(&story),
            FeedContentMode::Excerpt,
        );
        assert!(rss.contains("&lt;script&gt;&amp;&quot;&apos;"));
        assert!(!rss.contains("<script>"));
        assert!(rss.contains("Agence &lt;Test&gt;"));

        let atom = render_atom(
            "World Brief",
            &url,
            std::slice::from_ref(&story),
            FeedContentMode::Full,
        );
        assert!(atom.contains("<feed xmlns=\"http://www.w3.org/2005/Atom\""));
        assert!(atom.contains("Corps de l’article."));

        let rev = Revision {
            id: "rev-1".into(),
            story_id: "st-1".into(),
            title: "Close </script> safely".into(),
            standfirst: None,
            summary: None,
            body: vec![],
            language: "fr".into(),
            format: ArticleFormat::Brief,
            kind: ArticleKind::LegacySummary,
            topics: vec![],
            geography: vec![],
            created_at: Utc::now(),
        };
        let ld = article_json_ld(
            "World Brief",
            "https://news.invalid/story/st-1",
            &rev,
            "Desc",
        );
        assert!(ld.contains("\"@type\":\"Article\""));
        assert!(!ld.contains('<') && !ld.contains('>'));
        assert!(ld.contains("\\u003c/script\\u003e"));
    }
}
