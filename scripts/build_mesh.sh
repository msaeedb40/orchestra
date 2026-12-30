#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

IMAGE_TAG="${ORCHESTRA_MESH_TAG:-1.1}"
BUILD_IMAGE=0
INSTALL_FRR=true

for arg in "$@"; do
    case "$arg" in
        --image)
            BUILD_IMAGE=1
            ;;
        --tag=*)
            IMAGE_TAG="${arg#*=}"
            BUILD_IMAGE=1
            ;;
        --with-frr)
            INSTALL_FRR=true
            BUILD_IMAGE=1
            ;;
        --without-frr)
            INSTALL_FRR=false
            BUILD_IMAGE=1
            ;;
        -h|--help)
            echo "Usage: $0 [--image] [--tag=<TAG>] [--with-frr] [--without-frr]"
            echo "  --image        Build orchestra-mesh:<TAG> container image (default tag: 1.1, FRR enabled)"
            echo "  --tag=<TAG>    Override container image tag and build image"
            echo "  --with-frr     Include FRRouting (bgpd) package in mesh-runtime image (default)"
            echo "  --without-frr  Build mesh-runtime image without FRRouting package"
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
    echo "=== Building Container Image orchestra-mesh:${IMAGE_TAG} (INSTALL_FRR=${INSTALL_FRR}) ==="
    docker build --target mesh-runtime --build-arg "INSTALL_FRR=${INSTALL_FRR}" -t "orchestra-mesh:${IMAGE_TAG}" -f "${ROOT_DIR}/deployments/docker/Dockerfile.mesh" "${ROOT_DIR}"
fi



