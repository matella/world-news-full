# Archived Kubernetes manifests

Per **ADR 0034** (`docs/architecture/0034-canonical-deployment-and-recovery.md`) and issue #46,
**Docker Compose** (`docker/docker-compose.rust.yml`, becoming `docker/docker-compose.yml` upon
final cutover #49) is the single primary supported deployment path for World News.

The manifests in this directory (`k8s/*.yaml`) are **archived legacy artifacts** retained only
for historical reference until retired in #49:
- `postgres-deploy.yaml` already replaced the former `emptyDir` volume with a
  `PersistentVolumeClaim` (`postgres-data` mounted at `/var/lib/postgresql`) using `Recreate`
  strategy, and `deployment.yml` duplicate was removed in `f5e4819`.
- Do **not** apply `k8s/*.yaml` to a cluster without an explicit architectural decision to
  re-adopt Kubernetes and freshly verified manifests targeting the `world-news` Rust image.
