# Recovery and upgrade drill evidence (#47, #5)

- **Command:** `python scripts/drill_recovery.py`
- **Environment:** Isolated disposable `postgres:18-alpine` containers and uniquely named Docker
  volumes (zero shared host volumes, zero live host interaction).

## Measured results

| Check | Measured result | Status |
| --- | --- | --- |
| Postgres 18 `SHOW data_directory` | `/var/lib/postgresql/18/docker` (parent mount `/var/lib/postgresql`) | Pass |
| Container removal & recreation on same volume | Story count preserved (`1 == 1`) | Pass |
| Pre-migration binary compatibility guard | `GET /health/ready` returned `503` (`database=ok`, `schema_unavailable`) | Pass |
| Schema 22 migration (`world-news --migrate`) | `640.62 ms` (all 22 migrations recorded) | Pass |
| Logical backup (`pg_dump -Fc`) | `209,202 bytes` in `281.68 ms` | Pass |
| Fresh-volume restore (`pg_restore --exit-on-error`) | `1,265.54 ms` | Pass |
| Restored integrity counts | `1` story, `1` revision, `1` citation, `1` translation, `1` edition, `1` notice, `22` migrations | Pass |
| Restored HTTP smoke (`/`, `/edition/...`, `/story/...`, `?lang=en`, `/feed.xml`) | All `200 OK` with expected content | Pass |

## Recovery objective observations (unverified for live corpus size)

- On this synthetic baseline, dump + restore + boot took `< 3 s`. Real production RTO/RPO
  depend on the unverified production database size, backup cadence, and disk I/O; re-run
  timing against an authorised staging copy before committing to live SLAs.
