//! Bounded-cardinality operational metrics and request-ID propagation (#44).
//!
//! Labels are strictly allowlisted (route group + status class + fixed latency buckets);
//! raw paths, story IDs, queries, credentials, and personal reading data never enter metrics.

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

pub const ROUTE_GROUPS: [&str; 13] = [
    "home", "edition", "story", "archive", "search", "topics", "thread", "feeds", "sitemap",
    "assets", "admin", "health", "other",
];

const BUCKETS_MS: [u64; 7] = [10, 50, 100, 250, 500, 1000, 5000];

pub fn classify_route(matched: &str) -> &'static str {
    match matched {
        "/" => "home",
        "/edition/{date}" => "edition",
        "/story/{id}" => "story",
        "/archive" => "archive",
        "/recherche" => "search",
        "/sujets" => "topics",
        "/sujets/{id}" | "/thread/{id}" => "thread",
        "/feed.xml" | "/atom.xml" => "feeds",
        "/sitemap.xml" | "/sitemap/editions/{page}" | "/sitemap/stories/{page}" | "/robots.txt" => {
            "sitemap"
        }
        "/assets/reader.css" | "/assets/reader.js" => "assets",
        "/health/live" | "/health/ready" => "health",
        p if p == "/admin" || p.starts_with("/admin/") => "admin",
        _ => "other",
    }
}

pub fn classify_status(code: u16) -> &'static str {
    match code {
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        _ => "5xx",
    }
}

/// Accept a caller-supplied `x-request-id` only if strictly bounded ASCII `[A-Za-z0-9._-]`.
pub fn sanitize_request_id(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        Some(s.to_owned())
    } else {
        None
    }
}

#[derive(Default)]
struct RouteStats {
    count_2xx: u64,
    count_3xx: u64,
    count_4xx: u64,
    count_5xx: u64,
    buckets: [u64; 8], // 7 bounded + +Inf
    duration_ms_sum: u64,
}

#[derive(Default)]
pub struct PipelineMetrics {
    pub normalization_waiting: i64,
    pub normalization_oldest_age_seconds: i64,
    pub extraction_waiting: i64,
    pub extraction_oldest_age_seconds: i64,
    pub paused_feeds: i64,
    pub stale_feeds: i64,
    pub failed_jobs_24h: i64,
    pub last_ingest_success_age_seconds: Option<i64>,
}

pub struct Metrics {
    routes: Mutex<[RouteStats; 13]>,
    in_flight: AtomicU64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            routes: Mutex::new(std::array::from_fn(|_| RouteStats::default())),
            in_flight: AtomicU64::new(0),
        }
    }

    pub fn inc_in_flight(&self) {
        self.in_flight.fetch_add(1, Ordering::Relaxed);
    }

    pub fn dec_in_flight(&self) {
        self.in_flight.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn observe(&self, matched_route: &str, status: u16, duration_ms: u64) {
        let group = classify_route(matched_route);
        let idx = ROUTE_GROUPS
            .iter()
            .position(|g| *g == group)
            .unwrap_or(ROUTE_GROUPS.len() - 1);
        if let Ok(mut guard) = self.routes.lock() {
            let entry = &mut guard[idx];
            match status {
                200..=299 => entry.count_2xx += 1,
                300..=399 => entry.count_3xx += 1,
                400..=499 => entry.count_4xx += 1,
                _ => entry.count_5xx += 1,
            }
            entry.duration_ms_sum = entry.duration_ms_sum.saturating_add(duration_ms);
            for (i, &bound) in BUCKETS_MS.iter().enumerate() {
                if duration_ms <= bound {
                    entry.buckets[i] += 1;
                }
            }
            entry.buckets[7] += 1;
        }
    }

    pub fn render_prometheus(&self, pipeline: &PipelineMetrics, schema_ready: bool) -> String {
        let mut out = String::with_capacity(2048);
        out.push_str(
            "# HELP worldnews_schema_ready 1 when database and migrations match binary.\n",
        );
        out.push_str("# TYPE worldnews_schema_ready gauge\n");
        out.push_str(&format!(
            "worldnews_schema_ready {}\n",
            if schema_ready { 1 } else { 0 }
        ));
        out.push_str("# HELP worldnews_http_requests_in_flight Currently active HTTP requests.\n");
        out.push_str("# TYPE worldnews_http_requests_in_flight gauge\n");
        out.push_str(&format!(
            "worldnews_http_requests_in_flight {}\n",
            self.in_flight.load(Ordering::Relaxed)
        ));
        out.push_str("# HELP worldnews_http_requests_total Bounded HTTP request count by route group and status class.\n");
        out.push_str("# TYPE worldnews_http_requests_total counter\n");
        if let Ok(guard) = self.routes.lock() {
            for (i, group) in ROUTE_GROUPS.iter().enumerate() {
                let s = &guard[i];
                for (cls, count) in [
                    ("2xx", s.count_2xx),
                    ("3xx", s.count_3xx),
                    ("4xx", s.count_4xx),
                    ("5xx", s.count_5xx),
                ] {
                    if count > 0 {
                        out.push_str(&format!(
                            "worldnews_http_requests_total{{route=\"{group}\",status=\"{cls}\"}} {count}\n"
                        ));
                    }
                }
            }
            out.push_str("# HELP worldnews_http_request_duration_ms HTTP request latency histogram in milliseconds.\n");
            out.push_str("# TYPE worldnews_http_request_duration_ms histogram\n");
            for (i, group) in ROUTE_GROUPS.iter().enumerate() {
                let s = &guard[i];
                if s.buckets[7] == 0 {
                    continue;
                }
                for (b, &bound) in BUCKETS_MS.iter().enumerate() {
                    out.push_str(&format!(
                        "worldnews_http_request_duration_ms_bucket{{route=\"{group}\",le=\"{bound}\"}} {}\n",
                        s.buckets[b]
                    ));
                }
                out.push_str(&format!(
                    "worldnews_http_request_duration_ms_bucket{{route=\"{group}\",le=\"+Inf\"}} {}\n",
                    s.buckets[7]
                ));
                out.push_str(&format!(
                    "worldnews_http_request_duration_ms_sum{{route=\"{group}\"}} {}\n",
                    s.duration_ms_sum
                ));
                out.push_str(&format!(
                    "worldnews_http_request_duration_ms_count{{route=\"{group}\"}} {}\n",
                    s.buckets[7]
                ));
            }
        }
        out.push_str("# HELP worldnews_normalization_jobs_waiting Queued/running/retrying normalization jobs.\n");
        out.push_str("# TYPE worldnews_normalization_jobs_waiting gauge\n");
        out.push_str(&format!(
            "worldnews_normalization_jobs_waiting {}\n",
            pipeline.normalization_waiting
        ));
        out.push_str("# HELP worldnews_normalization_queue_oldest_seconds Age in seconds of oldest pending normalization job.\n");
        out.push_str("# TYPE worldnews_normalization_queue_oldest_seconds gauge\n");
        out.push_str(&format!(
            "worldnews_normalization_queue_oldest_seconds {}\n",
            pipeline.normalization_oldest_age_seconds
        ));
        out.push_str(
            "# HELP worldnews_extraction_jobs_waiting Queued/running/retrying extraction jobs.\n",
        );
        out.push_str("# TYPE worldnews_extraction_jobs_waiting gauge\n");
        out.push_str(&format!(
            "worldnews_extraction_jobs_waiting {}\n",
            pipeline.extraction_waiting
        ));
        out.push_str("# HELP worldnews_extraction_queue_oldest_seconds Age in seconds of oldest pending extraction job.\n");
        out.push_str("# TYPE worldnews_extraction_queue_oldest_seconds gauge\n");
        out.push_str(&format!(
            "worldnews_extraction_queue_oldest_seconds {}\n",
            pipeline.extraction_oldest_age_seconds
        ));
        out.push_str("# HELP worldnews_feeds_paused Number of paused feeds.\n");
        out.push_str("# TYPE worldnews_feeds_paused gauge\n");
        out.push_str(&format!(
            "worldnews_feeds_paused {}\n",
            pipeline.paused_feeds
        ));
        out.push_str(
            "# HELP worldnews_feeds_stale Number of enabled feeds overdue past 2x poll interval.\n",
        );
        out.push_str("# TYPE worldnews_feeds_stale gauge\n");
        out.push_str(&format!("worldnews_feeds_stale {}\n", pipeline.stale_feeds));
        out.push_str("# HELP worldnews_jobs_failed_24h Failed normalization/extraction jobs in the last 24 hours.\n");
        out.push_str("# TYPE worldnews_jobs_failed_24h gauge\n");
        out.push_str(&format!(
            "worldnews_jobs_failed_24h {}\n",
            pipeline.failed_jobs_24h
        ));
        if let Some(age) = pipeline.last_ingest_success_age_seconds {
            out.push_str("# HELP worldnews_ingest_last_success_age_seconds Seconds since the most recent successful feed fetch.\n");
            out.push_str("# TYPE worldnews_ingest_last_success_age_seconds gauge\n");
            out.push_str(&format!(
                "worldnews_ingest_last_success_age_seconds {age}\n"
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_metric_cardinality_and_sanitizes_request_ids() {
        assert_eq!(classify_route("/story/{id}"), "story");
        assert_eq!(classify_route("/some/arbitrary/user/path"), "other");
        assert_eq!(
            sanitize_request_id(Some("req-123_abc.1")),
            Some("req-123_abc.1".into())
        );
        assert_eq!(sanitize_request_id(Some("bad\r\nid")), None);
        assert_eq!(sanitize_request_id(Some(&"a".repeat(65))), None);

        let metrics = Metrics::new();
        metrics.observe("/story/{id}", 200, 12);
        metrics.observe("/story/{id}", 404, 5);
        let text = metrics.render_prometheus(&PipelineMetrics::default(), true);
        assert!(text.contains("worldnews_http_requests_total{route=\"story\",status=\"2xx\"} 1"));
        assert!(text.contains("worldnews_http_requests_total{route=\"story\",status=\"4xx\"} 1"));
        assert!(text.contains("worldnews_schema_ready 1"));
    }
}
