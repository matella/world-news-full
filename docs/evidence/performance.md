# Performance benchmark evidence (#45)

- **Command:** `python scripts/benchmark_rust.py` (unoptimized `target/debug/world-news`, local disposable `postgres:18-alpine`)
- **Hardware / OS:** Windows 11 (`10.0.26300`), 16 logical CPUs
- **Synthetic corpus:** 60 published editions, 300 published stories (`fr`/`en`/`nl`/`es`), 225 reviewed translations, 300 citations/source articles, 20 curated threads (100 memberships)

## Measured latencies (15 requests per route)

| Route | p50 (ms) | p95 (ms) | Max (ms) | Target p95 | Status |
| --- | ---: | ---: | ---: | ---: | --- |
| `/` (homepage) | 31.79 | 47.24 | 48.06 | < 150 ms | Pass |
| `/edition/2026-02-15` | 15.02 | 34.34 | 35.32 | < 150 ms | Pass |
| `/story/bench-story-1` | 22.21 | 39.11 | 45.82 | < 150 ms | Pass |
| `/archive` | 5.61 | 30.85 | 30.97 | < 150 ms | Pass |
| `/recherche?q=ferroviaire&topic=science` | 22.09 | 42.90 | 52.01 | < 150 ms | Pass |
| `/sujets` | 25.43 | 42.51 | 47.28 | < 150 ms | Pass |
| `/sujets/bench-thread-1` | 15.67 | 32.44 | 34.18 | < 150 ms | Pass |
| `/feed.xml` | 17.15 | 32.06 | 33.38 | < 150 ms | Pass |

## Concurrency, caching, probes and query plan

- **16 concurrent readers (160 mixed requests):** `0.91 s` wall time (`175.8 req/s`), p50 `79.0 ms`, p95 `133.86 ms`, max `163.47 ms`, zero errors.
- **ETag / correction invalidation:** `If-None-Match` returned `304 Not Modified`; immediately after correcting `bench-story-1` to revision 2, the same `If-None-Match` returned `200 OK` with a new `ETag` and corrected headline.
- **CLI healthcheck probes:** `world-news --healthcheck` (web) and `world-news --healthcheck-worker` (worker DB/schema) both exited `0` cleanly.
- **Search `EXPLAIN (ANALYZE, BUFFERS)`:** `actual time=0.736..0.745 ms` (`shared hit=62`). Note: on this 300-row corpus Postgres selects a hash join over the `security_barrier` view (`0.74 ms`); as corpus size grows into tens of thousands of rows, `story_revisions_search_gin` / `translations_search_gin` support indexed lookups and should be re-measured on real corpus scale before sizing production RAM.
- **Limitations:** Measured on debug build and local Docker; release builds (`--release`) are faster, while production disk/network latency and real archive row counts remain unverified until authorised staging discovery.
