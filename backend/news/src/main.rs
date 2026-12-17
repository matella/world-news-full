use std::{path::Path, process::ExitCode, sync::Arc};
use world_news::{auth, config::Config, legacy, persistence, web};

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(run());
    // Native DNS/parser tasks can outlive a cancelled worker budget. They hold no
    // DB transaction; do not wait indefinitely for blocking work during CLI exit.
    runtime.shutdown_timeout(std::time::Duration::from_secs(1));
    result
}
async fn run() -> Result<ExitCode, Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|arg| arg == "--healthcheck") {
        let target = arguments
            .get(1)
            .cloned()
            .or_else(|| {
                std::env::var("BIND_ADDR").ok().and_then(|addr| {
                    addr.parse::<std::net::SocketAddr>()
                        .ok()
                        .map(|sa| format!("http://127.0.0.1:{}/health/live", sa.port()))
                })
            })
            .unwrap_or_else(|| "http://127.0.0.1:3001/health/live".into());
        return run_http_healthcheck(&target).await;
    }
    if arguments == ["--healthcheck-worker"] {
        let config = Arc::new(Config::from_env().map_err(std::io::Error::other)?);
        let pool = persistence::pool(&config);
        let db_ok = persistence::database_available(&pool).await;
        let schema_ok = db_ok && persistence::schema_available(&pool).await;
        pool.close().await;
        let status = if schema_ok {
            "ok"
        } else if db_ok {
            "schema_unavailable"
        } else {
            "database_unavailable"
        };
        println!(
            "{}",
            serde_json::json!({
                "status": status,
                "database": if db_ok { "ok" } else { "error" },
                "schema": if schema_ok { "ok" } else { "unavailable" }
            })
        );
        return Ok(if schema_ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }
    if arguments
        .first()
        .is_some_and(|arg| arg == "--import-legacy")
    {
        if !(arguments.len() == 2
            || (arguments.len() == 3 && matches!(arguments[2].as_str(), "--apply" | "--dry-run")))
        {
            return Err("Usage: world-news --import-legacy FILE [--dry-run | --apply]".into());
        }
        let policy = Config::editorial_from_env().map_err(std::io::Error::other)?;
        let taxonomy = Config::taxonomy_from_env().map_err(std::io::Error::other)?;
        let plan = legacy::plan_file_with_taxonomy(
            Path::new(&arguments[1]),
            &policy.publication_timezone,
            &taxonomy,
        )?;
        let report = if arguments.get(2).is_some_and(|arg| arg == "--apply") {
            let config = Config::from_env().map_err(std::io::Error::other)?;
            let pool = persistence::pool(&config);
            let result = legacy::apply(&pool, &plan).await;
            pool.close().await;
            result?
        } else {
            plan.report
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(if report.quarantined.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        });
    }
    let config = Arc::new(Config::from_env().map_err(std::io::Error::other)?);
    if arguments == ["--check-config"] {
        println!("Configuration valid; no database connection or provider request made.");
        return Ok(ExitCode::SUCCESS);
    }
    let pool = persistence::pool(&config);
    if arguments.first().is_some_and(|a| a == "--poll-feed-once")
        || arguments == ["--recover-feed-leases-once"]
    {
        let poller = world_news::intake::poll::FeedPoller::new(pool.clone(), &config.public_url)
            .map_err(|e| std::io::Error::other(e.category()))?;
        let report = if arguments == ["--recover-feed-leases-once"] {
            serde_json::json!({"status":"recovered","attempts":poller.recover_expired().await?})
        } else {
            if arguments.len() != 2 {
                return Err("Usage: world-news --poll-feed-once FEED_ID".into());
            }
            use world_news::intake::poll::PollOutcome;
            match poller.poll_due(&arguments[1]).await? {
                PollOutcome::Disabled => serde_json::json!({"status":"disabled"}),
                PollOutcome::Paused => serde_json::json!({"status":"paused"}),
                PollOutcome::NotDue => serde_json::json!({"status":"not_due"}),
                PollOutcome::Cancelled => serde_json::json!({"status":"cancelled"}),
                PollOutcome::LeaseLost => serde_json::json!({"status":"lease_lost"}),
                PollOutcome::Recovered { attempt_id } => {
                    serde_json::json!({"status":"recovered","attempt_id":attempt_id})
                }
                PollOutcome::Modified {
                    attempt_id,
                    entries,
                } => {
                    serde_json::json!({"status":"modified","attempt_id":attempt_id,"entries":entries})
                }
                PollOutcome::Unchanged { attempt_id } => {
                    serde_json::json!({"status":"unchanged","attempt_id":attempt_id})
                }
                PollOutcome::Failed { attempt_id, error } => {
                    serde_json::json!({"status":"failed","attempt_id":attempt_id,"error":error.category()})
                }
            }
        };
        pool.close().await;
        println!("{}", serde_json::to_string(&report)?);
        return Ok(if report["status"] == "failed" {
            ExitCode::from(2)
        } else {
            ExitCode::SUCCESS
        });
    }
    if arguments == ["--work-intake-once"] {
        let policy = world_news::worker::WorkerPolicy::from_env().map_err(std::io::Error::other)?;
        let worker = world_news::worker::IntakeWorker::new(pool.clone(), &config.public_url)
            .map_err(|e| std::io::Error::other(e.category()))?;
        let report = worker.run_once(&policy).await;
        pool.close().await;
        println!("{}", serde_json::to_string(&report)?);
        return Ok(if report.succeeded() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        });
    }
    if arguments == ["--work-extraction-once"] {
        let queue = world_news::intake::extraction_jobs::ExtractionQueue::new(
            pool.clone(),
            &config.public_url,
        )
        .map_err(|e| std::io::Error::other(e.category()))?;
        let result = queue.work_once().await;
        pool.close().await;
        let result = result?;
        println!("{}", serde_json::to_string(&result)?);
        return Ok(
            if matches!(
                result,
                world_news::intake::extraction_jobs::ExtractionOutcome::Failed { .. }
            ) {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            },
        );
    }
    if arguments == ["--work-normalization-once"] {
        let result = world_news::intake::jobs::Queue::new(pool.clone())
            .work_once()
            .await;
        pool.close().await;
        let result = result?;
        println!("{}", serde_json::to_string(&result)?);
        return Ok(
            if matches!(result, world_news::intake::jobs::WorkOutcome::Failed { .. }) {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            },
        );
    }
    if arguments.first().is_some_and(|a| a == "--create-admin") {
        if arguments.len() != 3 {
            return Err(
                "Usage: world-news --create-admin USER editor|publisher; password on stdin".into(),
            );
        }
        let role = auth::Role::parse(&arguments[2])?;
        use std::io::Read;
        let mut password = zeroize::Zeroizing::new(String::new());
        std::io::stdin()
            .take(1027)
            .read_to_string(&mut password)
            .map_err(|_| std::io::Error::other("Cannot read password from stdin."))?;
        if password.len() > 1026 {
            return Err("Password input exceeds bootstrap limit.".into());
        }
        if password.ends_with('\n') {
            password.pop();
            if password.ends_with('\r') {
                password.pop();
            }
        }
        let result = auth::bootstrap(&pool, &arguments[1], role, password).await;
        pool.close().await;
        result?;
        println!("Account created; no default credentials or automatic sign-in.");
        return Ok(ExitCode::SUCCESS);
    }
    if arguments.first().is_some_and(|a| a == "--disable-admin") {
        if arguments.len() != 2 {
            return Err("Usage: world-news --disable-admin USER".into());
        }
        let result = auth::disable(&pool, &arguments[1]).await;
        pool.close().await;
        result?;
        println!("Account disabled; all its sessions revoked.");
        return Ok(ExitCode::SUCCESS);
    }
    if arguments == ["--migrate"] {
        let result = persistence::migrate(&pool).await;
        pool.close().await;
        result.map_err(|_| {
            std::io::Error::other(
                "Schema migration failed; verify connectivity, privileges and migration checksums.",
            )
        })?;
        println!("App-owned schema migrated successfully.");
        return Ok(ExitCode::SUCCESS);
    }
    if !arguments.is_empty() {
        return Err(
            "Usage: world-news [--check-config | --migrate | --import-legacy FILE [--dry-run | --apply] | --create-admin USER editor|publisher | --disable-admin USER]"
                .into(),
        );
    }
    let listener = tokio::net::TcpListener::bind(config.bind).await?;
    let editor_pool = persistence::editor_pool(&config);
    tracing::info!(address = %listener.local_addr()?, "Rust newspaper foundation listening");
    axum::serve(
        listener,
        web::router_with_editor(config, pool.clone(), editor_pool.clone()),
    )
    .with_graceful_shutdown(shutdown())
    .await?;
    pool.close().await;
    if let Some(editor_pool) = editor_pool {
        editor_pool.close().await;
    }
    Ok(ExitCode::SUCCESS)
}

async fn run_http_healthcheck(raw_url: &str) -> Result<ExitCode, Box<dyn std::error::Error>> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let parsed = url::Url::parse(raw_url)?;
    if parsed.scheme() != "http"
        || !matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
    {
        return Err("Healthcheck URL must target loopback HTTP only.".into());
    }
    let host = parsed.host_str().unwrap_or("127.0.0.1");
    let port = parsed.port().unwrap_or(80);
    let path = match parsed.query() {
        Some(q) => format!("{}?{q}", parsed.path()),
        None => parsed.path().to_owned(),
    };
    let timeout = std::time::Duration::from_secs(3);
    let probe = tokio::time::timeout(timeout, async {
        let mut stream = tokio::net::TcpStream::connect((host, port)).await?;
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nUser-Agent: world-news-healthcheck\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await?;
        let mut buf = Vec::new();
        stream.take(4096).read_to_end(&mut buf).await?;
        let first_line = String::from_utf8_lossy(&buf)
            .lines()
            .next()
            .unwrap_or("")
            .to_owned();
        Ok::<bool, std::io::Error>(first_line.starts_with("HTTP/1.1 200") || first_line.starts_with("HTTP/1.0 200"))
    })
    .await;
    match probe {
        Ok(Ok(true)) => {
            println!("{{\"status\":\"ok\"}}");
            Ok(ExitCode::SUCCESS)
        }
        _ => {
            eprintln!("{{\"status\":\"unhealthy\"}}");
            Ok(ExitCode::FAILURE)
        }
    }
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! { () = ctrl_c => {}, () = terminate => {} }
}
