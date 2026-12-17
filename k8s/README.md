# Retired Kubernetes manifests

Per **ADR 0034** (`docs/architecture/0034-canonical-deployment-and-recovery.md`), issue `#46`,
and cutover preparation `#49`, **Docker Compose** (`docker/docker-compose.yml` +
`docker/Dockerfile.world-news`) is the single canonical supported deployment path for World News.

The legacy Kubernetes manifests (`k8s/*.yaml` and `k8s/notes.md`) for the retired Next.js and
mock Rust services were removed in `#49`. See git history prior to `#49` for historical
reference, and read `docs/operations/deployment.md` and `docs/operations/cutover-checklist.md`
for the authoritative Rust deployment procedure.
