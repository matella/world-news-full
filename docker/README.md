# Docker Compose (docker)

This Compose file runs the transitional local stack: `postgres:18` (bound to `127.0.0.1:5433`)
and the standalone production Next.js `frontend` image (bound to `127.0.0.1:3012`).
It does not start the legacy Rust mock services or the new `world-news` Rust application.

Read `docs/operations/transitional-safety.md` before running Compose or upgrading an existing host.

## Required environment variables

- `WORLDNEWS_DB_PASSWORD`: Postgres password for the `worldnews` user
- `DATABASE_URL`: explicit Postgres connection string for the frontend (URL-encoded password)
- Optional: `NEWS_ADMIN_USER` and `NEWS_ADMIN_PASSWORD` to enable transitional `/admin` access (disabled when unset)

## Run locally

```bash
cd docker
docker compose up --build
```

For the new Rust application (`backend/news`), run it separately via `cargo run -p world-news` (see `backend/news/README.md`).
