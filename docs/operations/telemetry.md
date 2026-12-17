# Structured telemetry, truthful health checks and operational status (#44)

All telemetry and health endpoints work locally without mandatory hosted monitoring services.

## Health probes

| Endpoint / Command | Scope | Auth | Behaviour |
| --- | --- | --- | --- |
| `GET /health/live` | Process liveness only | Anonymous | Always `200 {"status":"ok"}` when serving HTTP; zero DB queries. |
| `GET /health/ready` | Database & schema readiness | Anonymous | `200` when DB reachable and schema checksums match binary; `503` separating `database_unavailable` vs `schema_unavailable`. |
| `world-news --healthcheck [URL]` | Container web probe (no `curl`) | Loopback HTTP | Bounded 3s TCP/HTTP check against loopback `/health/live`; exit `0` on `200`, `1` otherwise. |
| `world-news --healthcheck-worker` | Container worker probe | Worker DB URL | Checks DB connectivity + schema readiness, closes pool, prints JSON, exits `0`/`1` immediately. |
| `GET /admin/status` | Full operational + pipeline freshness | Live `Permission::Edit` | Returns liveness, DB/schema state, normalization/extraction queue depth & oldest age, paused/stale feeds, 24h failures, and last ingest success age. |
| `GET /admin/metrics` | Prometheus text exposition | Live `Permission::Edit` | Bounded-cardinality metrics (`13` allowlisted route groups × `4` status classes × `8` latency buckets + pipeline gauges). |

## Request correlation and redaction

- Every HTTP request carries `X-Request-Id` (sanitized caller ASCII `[A-Za-z0-9._-]` up to 64
  chars, or server-generated monotonic ID), logged structurally via `tracing` along with
  matched route template, HTTP method, status, and latency.
- Database URLs/credentials (`Config` custom `Debug`, `disable_statement_logging`), article
  payloads, query strings, and personal reading data are never logged or exported in metrics.
- No external alerting destinations or notifications are configured.
