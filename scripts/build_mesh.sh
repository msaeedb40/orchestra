#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

IMAGE_TAG="${ORCHESTRA_MESH_TAG:-1.1}"
BUILD_IMAGE=0

for arg in "$@"; do
    case "$arg" in
        --image)
            BUILD_IMAGE=1
            ;;
        --tag=*)
            IMAGE_TAG="${arg#*=}"
            BUILD_IMAGE=1
            ;;
        -h|--help)
            echo "Usage: $0 [--image] [--tag=<TAG>]"
            echo "  --image       Build orchestra-mesh:<TAG> container image (default tag: 1.1)"
            echo "  --tag=<TAG>   Override container image tag and build image"
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 1
            ;;
    esac
done

echo "=== Building Orchestra Mesh (Release) ==="
cd "${ROOT_DIR}"
cargo build --release -p orchestra-mesh

echo "=== Build Complete ==="
echo "Binary available at:"
echo "  - target/release/orchestra-mesh"

if [[ $BUILD_IMAGE -eq 1 ]]; then
    echo "=== Building Container Image orchestra-mesh:${IMAGE_TAG} ==="
    docker build --target mesh-runtime -t "orchestra-mesh:${IMAGE_TAG}" -f "${ROOT_DIR}/deployments/docker/Dockerfile.mesh" "${ROOT_DIR}"
fi



