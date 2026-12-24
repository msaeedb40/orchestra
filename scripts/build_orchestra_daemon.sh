#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

IMAGE_TAG="${ORCHESTRA_DAEMON_TAG:-1.1}"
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
            echo "  --image       Build orchestra-daemon:<TAG> container image (default tag: 1.1)"
            echo "  --tag=<TAG>   Override container image tag and build image"
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 1
            ;;
    esac
done

echo "=== Building Orchestra daemon (Release) ==="
cd "${ROOT_DIR}"
cargo build --release -p orchestra-daemon

echo "=== Build Complete ==="
echo "Binary available at:"
echo "  - target/release/orchestra-daemon"

if [[ $BUILD_IMAGE -eq 1 ]]; then
    echo "=== Building Container Image orchestra-daemon:${IMAGE_TAG} ==="
    docker build --target runtime -t "orchestra-daemon:${IMAGE_TAG}" -f "${ROOT_DIR}/deployments/docker/Dockerfile.daemon" "${ROOT_DIR}"
fi






