#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

IMAGE_TAG="${ORCHESTRA_OBSERVE_TAG:-1.2.1}"
BUILD_IMAGE=0
BUILD_BACKEND=0
BUILD_UI=0

for arg in "$@"; do
    case "$arg" in
        --image)
            BUILD_IMAGE=1
            ;;
        --backend)
            BUILD_BACKEND=1
            ;;
        --ui)
            BUILD_UI=1
            ;;
        --all)
            BUILD_IMAGE=1
            BUILD_BACKEND=1
            BUILD_UI=1
            ;;
        --tag=*)
            IMAGE_TAG="${arg#*=}"
            BUILD_IMAGE=1
            ;;
        -h|--help)
            echo "Usage: $0 [--image] [--backend] [--ui] [--all] [--tag=<TAG>]"
            echo "  --image       Build orchestra-observe:<TAG> container image (default tag: 1.2.1)"
            echo "  --backend     Build orchestra-backend:<TAG> container image"
            echo "  --ui          Build orchestra-ebpf-ui:<TAG> container image"
            echo "  --all         Build orchestra-observe, orchestra-backend, and orchestra-ebpf-ui images"
            echo "  --tag=<TAG>   Override container image tag (also enables --image)"
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 1
            ;;
    esac
done

echo "=== Building Orchestra Observability Engine (Release) ==="
cd "${ROOT_DIR}"
cargo build --release -p orchestra-observability --bin orchestra-observe

echo "=== Build Complete ==="
echo "Binary available at:"
echo "  - target/release/orchestra-observe"

if [[ $BUILD_IMAGE -eq 1 ]]; then
    echo "=== Building Container Image orchestra-observe:${IMAGE_TAG} ==="
    docker build --target observe-runtime -t "orchestra-observe:${IMAGE_TAG}" -f "${ROOT_DIR}/deployments/docker/Dockerfile.observe" "${ROOT_DIR}"
fi

if [[ $BUILD_BACKEND -eq 1 ]]; then
    echo "=== Building Container Image orchestra-backend:${IMAGE_TAG} ==="
    docker build -t "orchestra-backend:${IMAGE_TAG}" -f "${ROOT_DIR}/deployments/observability/orchestra-backend/Dockerfile.backend" "${ROOT_DIR}"
fi

if [[ $BUILD_UI -eq 1 ]]; then
    echo "=== Building Container Image orchestra-ebpf-ui:${IMAGE_TAG} ==="
    docker build -t "orchestra-ebpf-ui:${IMAGE_TAG}" -f "${ROOT_DIR}/deployments/observability/orchestra-ebpf-ui/Dockerfile.ui" "${ROOT_DIR}/deployments/observability/orchestra-ebpf-ui"
fi
