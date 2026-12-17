use crate::{
    domain::EditorialPolicy, syndication::FeedContentMode, taxonomy::Taxonomy, theme::Theme,
};
use sqlx::{
    ConnectOptions,
    postgres::{PgConnectOptions, PgSslMode},
};
use std::{fmt, net::SocketAddr};
use url::Url;

pub struct Config {
    pub bind: SocketAddr,
    pub public_url: Url,
    pub masthead: String,
    pub theme: Theme,
    pub feed_content_mode: FeedContentMode,
    pub editorial: EditorialPolicy,
    pub taxonomy: Taxonomy,
    database: PgConnectOptions,
    editor_database: Option<PgConnectOptions>,
}

// Explicitly omit database options, credentials and configuration file contents.
impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("bind", &self.bind)
            .field("database", &"[redacted]")
            .finish_non_exhaustive()
    }
}

impl Config {
    pub fn editorial_from_env() -> Result<EditorialPolicy, &'static str> {
        Self::editorial_from_lookup(|key| std::env::var(key).ok())
    }

    fn editorial_from_lookup(
        get: impl Fn(&str) -> Option<String>,
    ) -> Result<EditorialPolicy, &'static str> {
        let text = match get("NEWS_EDITORIAL_CONFIG") {
            Some(path) => {
                use std::io::Read;
                let mut bytes = Vec::new();
                std::fs::File::open(path)
                    .map_err(|_| "Cannot read NEWS_EDITORIAL_CONFIG")?
                    .take(65537)
                    .read_to_end(&mut bytes)
                    .map_err(|_| "Cannot read NEWS_EDITORIAL_CONFIG")?;
                String::from_utf8(bytes).map_err(|_| "Invalid editorial policy encoding")?
            }
            None => include_str!("../../../config/editorial.json").to_owned(),
        };
        EditorialPolicy::parse(&text)
    }
    pub fn taxonomy_from_env() -> Result<Taxonomy, &'static str> {
        Self::taxonomy_from_lookup(|key| std::env::var(key).ok())
    }
    fn taxonomy_from_lookup(
        get: impl Fn(&str) -> Option<String>,
    ) -> Result<Taxonomy, &'static str> {
        use std::io::Read;
        match get("NEWS_TAXONOMY_CONFIG") {
            None => Ok(Taxonomy::repository()),
            Some(path) => {
                let mut bytes = Vec::new();
                std::fs::File::open(path)
                    .map_err(|_| "Cannot read NEWS_TAXONOMY_CONFIG")?
                    .take(65537)
                    .read_to_end(&mut bytes)
                    .map_err(|_| "Cannot read NEWS_TAXONOMY_CONFIG")?;
                let text = std::str::from_utf8(&bytes).map_err(|_| "Invalid taxonomy encoding")?;
                Taxonomy::parse(text)
            }
        }
    }
    pub fn from_env() -> Result<Self, &'static str> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, &'static str> {
        let production = match get("APP_ENV").as_deref().unwrap_or("development") {
            "development" => false,
            "production" => true,
            _ => return Err("APP_ENV must be development or production"),
        };
        let bind = get("BIND_ADDR")
            .unwrap_or_else(|| "127.0.0.1:3001".into())
            .parse()
            .map_err(|_| "BIND_ADDR must be an IP address and port")?;
        let public_url =
            Url::parse(&get("PUBLIC_URL").unwrap_or_else(|| "http://localhost:3001".into()))
                .map_err(|_| "PUBLIC_URL must be an HTTP(S) origin")?;
        if !matches!(public_url.scheme(), "http" | "https")
            || public_url.host_str().is_none()
            || !public_url.username().is_empty()
            || public_url.password().is_some()
            || public_url.query().is_some()
            || public_url.fragment().is_some()
            || public_url.path() != "/"
        {
            return Err("PUBLIC_URL must be an HTTP(S) origin without credentials, path or query");
        }
        if production && public_url.scheme() != "https" {
            return Err("Production PUBLIC_URL must use HTTPS");
        }
        let database_url = get("DATABASE_URL").ok_or("DATABASE_URL is required")?;
        let database = Self::connection(&database_url, production)?;
        let editorial = Self::editorial_from_lookup(&get)?;
        let taxonomy = Self::taxonomy_from_lookup(&get)?;
        if editorial
            .edition
            .required_sections
            .iter()
            .any(|id| taxonomy.fallback.id != *id && !taxonomy.sections.iter().any(|s| s.id == *id))
        {
            return Err("Edition policy refers to an unknown section");
        }
        let editor_database = match get("NEWS_ADMIN_ENABLED").as_deref().unwrap_or("false") {
            "false" => None,
            "true" => {
                let local_http = !production
                    && matches!(
                        public_url.host_str(),
                        Some("localhost" | "127.0.0.1" | "[::1]")
                    );
                if public_url.scheme() != "https" && !local_http {
                    return Err("Admin requires HTTPS, except loopback development");
                }
                let editor_url =
                    get("EDITOR_DATABASE_URL").ok_or("Admin requires EDITOR_DATABASE_URL")?;
                let editor = Self::connection(&editor_url, production)?;
                if database.get_host() != editor.get_host()
                    || database.get_port() != editor.get_port()
                    || database.get_database() != editor.get_database()
                    || database.get_socket() != editor.get_socket()
                {
                    return Err("Reader and editor must use the same database host, port and name");
                }
                Some(editor)
            }
            _ => return Err("NEWS_ADMIN_ENABLED must be true or false"),
        };
        let masthead = get("NEWS_MASTHEAD").unwrap_or_else(|| "The World Brief".into());
        if masthead.trim().is_empty() || masthead.chars().count() > 120 {
            return Err("NEWS_MASTHEAD must contain 1 to 120 characters");
        }
        let theme = Theme::from_lookup(&get);
        let feed_content_mode =
            FeedContentMode::from_env_value(get("NEWS_FEED_CONTENT_MODE").as_deref())?;
        Ok(Self {
            bind,
            public_url,
            masthead,
            theme,
            feed_content_mode,
            editorial,
            taxonomy,
            database: database.disable_statement_logging(),
            editor_database,
        })
    }

    fn connection(database_url: &str, production: bool) -> Result<PgConnectOptions, &'static str> {
        let parsed = Url::parse(database_url).map_err(|_| "Invalid Postgres DATABASE_URL")?;
        if !matches!(parsed.scheme(), "postgres" | "postgresql")
            || parsed.host_str().is_none()
            || parsed.path().trim_matches('/').is_empty()
        {
            return Err("DATABASE_URL must specify a Postgres host and database");
        }
        let mut database: PgConnectOptions = database_url
            .parse()
            .map_err(|_| "Invalid Postgres connection options")?;
        if production {
            if parsed.query_pairs().any(|(key, value)| {
                matches!(key.as_ref(), "sslmode" | "ssl-mode") && value != "verify-full"
            }) {
                return Err("Production database TLS requires sslmode=verify-full");
            }
            database = database.ssl_mode(PgSslMode::VerifyFull);
        }
        Ok(database.disable_statement_logging())
    }

    pub(crate) fn database_options(&self) -> PgConnectOptions {
        self.database.clone().options([
            ("search_path", "news,pg_catalog"),
            ("statement_timeout", "5000"),
            ("lock_timeout", "3000"),
        ])
    }

    pub fn admin_enabled(&self) -> bool {
        self.editor_database.is_some()
    }
    pub(crate) fn editor_database_options(&self) -> Option<PgConnectOptions> {
        self.editor_database.clone().map(|options| {
            options.options([
                ("search_path", "news,pg_catalog"),
                ("statement_timeout", "5000"),
                ("lock_timeout", "3000"),
            ])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    fn parse(values: &[(&str, &str)]) -> Result<Config, &'static str> {
        let env: HashMap<_, _> = values.iter().copied().collect();
        Config::from_lookup(|key| env.get(key).map(|value| value.to_string()))
    }

    #[test]
    fn admin_requires_explicit_writer_and_safe_public_origin() {
        let base = [
            ("DATABASE_URL", "postgres://reader:synthetic@localhost/news"),
            ("NEWS_ADMIN_ENABLED", "true"),
        ];
        assert!(parse(&base).is_err());
        let enabled = [
            base[0],
            base[1],
            (
                "EDITOR_DATABASE_URL",
                "postgres://writer:synthetic-writer@localhost/news",
            ),
        ];
        let config = parse(&enabled).unwrap();
        assert!(config.admin_enabled());
        assert!(!format!("{config:?}").contains("synthetic-writer"));
        assert!(
            parse(&[
                enabled[0],
                enabled[1],
                (
                    "EDITOR_DATABASE_URL",
                    "postgres://writer:synthetic@localhost/another"
                )
            ])
            .is_err()
        );
        assert!(
            parse(&[
                enabled[0],
                enabled[1],
                (
                    "EDITOR_DATABASE_URL",
                    "postgres://writer:synthetic@localhost/news?dbname=another"
                )
            ])
            .is_err()
        );
        assert!(
            parse(&[
                enabled[0],
                enabled[1],
                (
                    "EDITOR_DATABASE_URL",
                    "postgres://writer:synthetic@localhost/news?host=other.invalid"
                )
            ])
            .is_err()
        );
        assert!(
            parse(&[
                enabled[0],
                enabled[1],
                enabled[2],
                ("PUBLIC_URL", "http://news.invalid")
            ])
            .is_err()
        );
        assert!(
            parse(&[
                enabled[0],
                enabled[1],
                enabled[2],
                ("PUBLIC_URL", "https://news.invalid")
            ])
            .is_ok()
        );
        assert!(
            parse(&[
                ("DATABASE_URL", "postgres://localhost/news"),
                ("NEWS_ADMIN_ENABLED", "1")
            ])
            .is_err()
        );
        assert!(
            parse(&[
                ("DATABASE_URL", "postgres://localhost/news"),
                ("NEWS_ADMIN_ENABLED", "true"),
                ("APP_ENV", "production"),
                ("PUBLIC_URL", "https://news.invalid"),
                (
                    "EDITOR_DATABASE_URL",
                    "postgres://localhost/news?sslmode=disable"
                )
            ])
            .is_err()
        );
    }

    #[test]
    fn explicit_database_and_redacted_debug() {
        assert!(parse(&[]).is_err());
        let config = parse(&[(
            "DATABASE_URL",
            "postgres://reader:fixture-private@localhost/news",
        )])
        .unwrap();
        assert!(!format!("{config:?}").contains("fixture-private"));
        assert!(
            parse(&[(
                "DATABASE_URL",
                "https://reader:fixture-private@localhost/news"
            )])
            .is_err()
        );
    }

    #[test]
    fn production_requires_https_and_verified_database_tls() {
        let base = [
            ("APP_ENV", "production"),
            ("PUBLIC_URL", "https://news.invalid"),
            ("DATABASE_URL", "postgres://reader:fixture@localhost/news"),
        ];
        assert!(parse(&base).is_ok());
        assert!(
            parse(&[
                ("APP_ENV", "production"),
                ("DATABASE_URL", "postgres://localhost/news")
            ])
            .is_err()
        );
        assert!(
            parse(&[
                ("APP_ENV", "production"),
                ("PUBLIC_URL", "https://news.invalid"),
                ("DATABASE_URL", "postgres://localhost/news?sslmode=disable")
            ])
            .is_err()
        );
        assert!(
            parse(&[
                ("APP_ENV", "production"),
                ("PUBLIC_URL", "https://news.invalid"),
                ("DATABASE_URL", "postgres://localhost/news?ssl-mode=disable")
            ])
            .is_err()
        );
    }

    #[test]
    fn rejects_ambiguous_public_urls_and_bad_bind_addresses() {
        for url in [
            "https://user:secret@news.invalid",
            "https://news.invalid/path",
            "https://news.invalid/?secret=1",
        ] {
            assert!(
                parse(&[
                    ("DATABASE_URL", "postgres://localhost/news"),
                    ("PUBLIC_URL", url)
                ])
                .is_err()
            );
        }
        assert!(
            parse(&[
                ("DATABASE_URL", "postgres://localhost/news"),
                ("BIND_ADDR", "bad")
            ])
            .is_err()
        );
    }
}

#[cfg(test)]
mod taxonomy_tests {
    use super::*;
    #[test]
    fn taxonomy_file_override_is_bounded_and_errors_redact_paths() {
        let path = std::env::temp_dir().join(format!(
            "worldnews-taxonomy-{}-config.json",
            std::process::id()
        ));
        let mut policy = Taxonomy::repository();
        policy.sections.swap(0, 2);
        std::fs::write(&path, serde_json::to_vec(&policy).unwrap()).unwrap();
        let get = |key: &str| match key {
            "DATABASE_URL" => Some("postgres://fixture:synthetic@127.0.0.1/news".into()),
            "NEWS_TAXONOMY_CONFIG" => Some(path.to_str().unwrap().into()),
            _ => None,
        };
        assert_eq!(
            Config::from_lookup(get).unwrap().taxonomy.fingerprint(),
            policy.fingerprint()
        );
        std::fs::write(&path, " ".repeat(65537)).unwrap();
        assert_eq!(
            Config::from_lookup(get).unwrap_err(),
            "Taxonomy exceeds 64 KiB"
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            Config::from_lookup(get).unwrap_err(),
            "Cannot read NEWS_TAXONOMY_CONFIG"
        );
    }
}

#[cfg(test)]
mod editorial_policy_tests {
    use super::*;
    #[test]
    fn policy_file_is_bounded_validated_and_does_not_expose_paths() {
        let path = std::env::temp_dir().join(format!(
            "worldnews-editorial-{}-private-marker.json",
            std::process::id()
        ));
        let mut policy = EditorialPolicy::repository();
        policy.formats.brief.max_words = 140;
        std::fs::write(&path, serde_json::to_vec(&policy).unwrap()).unwrap();
        let get = |key: &str| match key {
            "DATABASE_URL" => Some("postgres://fixture:synthetic@127.0.0.1/news".into()),
            "NEWS_EDITORIAL_CONFIG" => Some(path.to_str().unwrap().into()),
            _ => None,
        };
        assert_eq!(
            Config::from_lookup(get)
                .unwrap()
                .editorial
                .formats
                .brief
                .max_words,
            140
        );
        policy.edition.required_sections = vec!["not-a-configured-section".into()];
        std::fs::write(&path, serde_json::to_vec(&policy).unwrap()).unwrap();
        assert_eq!(
            Config::from_lookup(get).unwrap_err(),
            "Edition policy refers to an unknown section"
        );
        std::fs::write(&path, " ".repeat(65537)).unwrap();
        assert_eq!(
            Config::from_lookup(get).unwrap_err(),
            "Editorial policy exceeds its size limit"
        );
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert_eq!(
            Config::from_lookup(get).unwrap_err(),
            "Invalid editorial policy encoding"
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            Config::from_lookup(get).unwrap_err(),
            "Cannot read NEWS_EDITORIAL_CONFIG"
        );
    }
}
