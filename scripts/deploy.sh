#!/usr/bin/env bash
set -euo pipefail

# Usage: ./scripts/deploy.sh <project> [tag]
# Examples:
#   ./scripts/deploy.sh frontend
#   ./scripts/deploy.sh ai-service abcd123

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PROJECT="${1:-}"
TAG="${2:-}"

if [ -z "$PROJECT" ]; then
  echo "Usage: $0 <project> [tag]" >&2
  exit 2
fi

cd "$REPO_ROOT"
if [ -z "$TAG" ]; then
  TAG=$(git rev-parse --short HEAD || date +%s)
fi

echo "Deploying project=$PROJECT tag=$TAG"

case "$PROJECT" in
  frontend)
    IMAGE_NAME="world-news-frontend"
    BUILD_CONTEXT="frontend"
    DOCKERFILE="$REPO_ROOT/frontend/Dockerfile"
    K8S_NAME="frontend"
    K8S_MANIFEST="k8s/frontend.yaml"
    ;;
  ai-service|ai_service)
    IMAGE_NAME="world-news-ai-service"
    BUILD_CONTEXT="."
    DOCKERFILE="$REPO_ROOT/docker/Dockerfiles/ai.Dockerfile"
    K8S_NAME="ai-service"
    K8S_MANIFEST="k8s/ai-service.yaml"
    ;;
  api-gateway|api_gateway)
    IMAGE_NAME="world-news-api-gateway"
    BUILD_CONTEXT="."
    DOCKERFILE="$REPO_ROOT/docker/Dockerfiles/api.Dockerfile"
    K8S_NAME="api-gateway"
    K8S_MANIFEST="k8s/api-gateway.yaml"
    ;;
  scraper)
    IMAGE_NAME="world-news-scraper"
    BUILD_CONTEXT="."
    DOCKERFILE="$REPO_ROOT/docker/Dockerfiles/scraper.Dockerfile"
    K8S_NAME="scraper"
    K8S_MANIFEST="k8s/scraper.yaml"
    ;;
  *)
    echo "Unknown project: $PROJECT" >&2
    exit 3
    ;;
esac

echo "Building Docker image ${IMAGE_NAME}:${TAG} from ${BUILD_CONTEXT}"
if [ ! -f "$DOCKERFILE" ]; then
  echo "Dockerfile not found at $DOCKERFILE" >&2
  exit 4
fi

docker build -t "${IMAGE_NAME}:${TAG}" -f "$DOCKERFILE" "$REPO_ROOT/$BUILD_CONTEXT"

# Try to make the image available to k3s. k3s often runs containerd; the easiest
# approach is to import the image into the k3s containerd instance. If your k3s
# is configured to use Docker, the image will already be available.

if command -v k3s >/dev/null 2>&1; then
  echo "Detected k3s on host — importing image into k3s containerd"
  # Use sudo where necessary (k3s typically requires root)
  docker save "${IMAGE_NAME}:${TAG}" | sudo k3s ctr images import -
else
  echo "k3s command not found. If your cluster does not see Docker images,
please configure a registry or run this script on the k3s host where ctr is available."
fi

K8S_NAMESPACE="${K8S_NAMESPACE:-world-news}"
echo "Updating Kubernetes deployment '${K8S_NAME}' in namespace '${K8S_NAMESPACE}' to image ${IMAGE_NAME}:${TAG}"
if kubectl -n "${K8S_NAMESPACE}" set image "deployment/${K8S_NAME}" "${K8S_NAME}=${IMAGE_NAME}:${TAG}"; then
  echo "Deployment updated via kubectl set image"
else
  echo "kubectl set image failed — trying to apply k8s manifest at ${K8S_MANIFEST} if present"
  if [ -f "$REPO_ROOT/${K8S_MANIFEST}" ]; then
    kubectl apply -f "$REPO_ROOT/${K8S_MANIFEST}"
  else
    echo "No manifest found at ${K8S_MANIFEST} — please create one or update your cluster manually." >&2
    exit 5
  fi
fi

echo "Deployment finished for ${PROJECT}:${TAG}"
