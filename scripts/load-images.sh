#!/usr/bin/env bash
set -euo pipefail

# Load Orchestra Docker images into all running Orchestra Kubernetes node
# containers (containerd namespace: k8s.io).
#
# Usage:
#   ./scripts/load-images.sh [options]
#
# Options:
#   -c, --cluster <name>   Load only into nodes whose container name starts with "<name>-"
#   -d, --daemon <image>   Daemon image (default: ${ORCHESTRA_DAEMON_IMAGE:-orchestra-daemon:1.1})
#   -m, --mesh <image>     Mesh agent image (default: ${ORCHESTRA_MESH_IMAGE:-orchestra-mesh:1.1})
#   -o, --observe <image>  Observability image (default: ${ORCHESTRA_OBSERVE_IMAGE:-orchestra-observe:1.2.1})
#   -b, --backend <image>  Observability backend image (default: ${ORCHESTRA_BACKEND_IMAGE:-orchestra-backend:1.2.1})
#   -u, --ui <image>       Observability Angular UI image (default: ${ORCHESTRA_UI_IMAGE:-orchestra-ebpf-ui:1.2.1})
#   -h, --help             Show this help message

CLUSTER_FILTER=""
DAEMON_IMAGE="${ORCHESTRA_DAEMON_IMAGE:-orchestra-daemon:1.1}"
MESH_IMAGE="${ORCHESTRA_MESH_IMAGE:-orchestra-mesh:1.1}"
OBSERVE_IMAGE="${ORCHESTRA_OBSERVE_IMAGE:-orchestra-observe:1.2.1}"
BACKEND_IMAGE="${ORCHESTRA_BACKEND_IMAGE:-orchestra-backend:1.2.1}"
UI_IMAGE="${ORCHESTRA_UI_IMAGE:-orchestra-ebpf-ui:1.2.1}"
REQUIRE_BACKEND=0
REQUIRE_UI=0

usage() {
  sed -n '4,17p' "$0" | sed 's/^# \{0,1\}//'
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -c|--cluster)
      CLUSTER_FILTER="${2:-}"
      [[ -n "$CLUSTER_FILTER" ]] || { echo "Error: --cluster requires a value" >&2; exit 1; }
      shift 2
      ;;
    -d|--daemon)
      DAEMON_IMAGE="${2:-}"
      [[ -n "$DAEMON_IMAGE" ]] || { echo "Error: --daemon requires a value" >&2; exit 1; }
      shift 2
      ;;
    -m|--mesh)
      MESH_IMAGE="${2:-}"
      [[ -n "$MESH_IMAGE" ]] || { echo "Error: --mesh requires a value" >&2; exit 1; }
      shift 2
      ;;
    -o|--observe)
      OBSERVE_IMAGE="${2:-}"
      [[ -n "$OBSERVE_IMAGE" ]] || { echo "Error: --observe requires a value" >&2; exit 1; }
      shift 2
      ;;
    -b|--backend)
      BACKEND_IMAGE="${2:-}"
      REQUIRE_BACKEND=1
      [[ -n "$BACKEND_IMAGE" ]] || { echo "Error: --backend requires a value" >&2; exit 1; }
      shift 2
      ;;
    -u|--ui)
      UI_IMAGE="${2:-}"
      REQUIRE_UI=1
      [[ -n "$UI_IMAGE" ]] || { echo "Error: --ui requires a value" >&2; exit 1; }
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Error: unknown option '$1'" >&2
      usage >&2
      exit 1
      ;;
  esac
done

command -v docker >/dev/null 2>&1 || { echo "Error: docker not found in PATH" >&2; exit 1; }

# Required core images.
IMAGES_TO_LOAD=()
for img in "$DAEMON_IMAGE" "$MESH_IMAGE" "$OBSERVE_IMAGE"; do
  if ! docker image inspect "$img" >/dev/null 2>&1; then
    echo "Error: local Docker image '$img' not found" >&2
    if [[ "$img" == "$DAEMON_IMAGE" ]]; then
      echo "Hint: build it first with ./scripts/build_orchestra_daemon.sh --image" >&2
    elif [[ "$img" == "$MESH_IMAGE" ]]; then
      echo "Hint: build it first with ./scripts/build_mesh.sh --image" >&2
    elif [[ "$img" == "$OBSERVE_IMAGE" ]]; then
      echo "Hint: build it first with ./scripts/build_observe.sh --image" >&2
    fi
    exit 1
  fi
  IMAGES_TO_LOAD+=("$img")
done

# Optional observability UI & backend images (required only if explicitly passed).
if docker image inspect "$BACKEND_IMAGE" >/dev/null 2>&1; then
  IMAGES_TO_LOAD+=("$BACKEND_IMAGE")
elif [[ $REQUIRE_BACKEND -eq 1 ]]; then
  echo "Error: local Docker image '$BACKEND_IMAGE' not found" >&2
  echo "Hint: build it first with ./scripts/build_observe.sh --backend" >&2
  exit 1
else
  echo "Note: skipping optional image '$BACKEND_IMAGE' (build with ./scripts/build_observe.sh --backend)"
fi

if docker image inspect "$UI_IMAGE" >/dev/null 2>&1; then
  IMAGES_TO_LOAD+=("$UI_IMAGE")
elif [[ $REQUIRE_UI -eq 1 ]]; then
  echo "Error: local Docker image '$UI_IMAGE' not found" >&2
  echo "Hint: build it first with ./scripts/build_observe.sh --ui" >&2
  exit 1
else
  echo "Note: skipping optional image '$UI_IMAGE' (build with ./scripts/build_observe.sh --ui)"
fi

# Discover target node containers.
mapfile -t ALL_NODES < <(docker ps --format '{{.Names}}\t{{.Image}}' | awk -F'\t' '$2 ~ /^orchestra-node:/ { print $1 }' | sort)
NODES=()
for node in "${ALL_NODES[@]}"; do
  if [[ -z "$CLUSTER_FILTER" || "$node" == "${CLUSTER_FILTER}-"* ]]; then
    NODES+=("$node")
  fi
done

if [[ ${#NODES[@]} -eq 0 ]]; then
  if [[ -n "$CLUSTER_FILTER" ]]; then
    echo "Error: no running orchestra-node containers found for cluster '$CLUSTER_FILTER'" >&2
  else
    echo "Error: no running orchestra-node containers found" >&2
  fi
  exit 1
fi

TAR_PATH="$(mktemp /tmp/orchestra-images.XXXXXX.tar)"
NODE_TAR="/tmp/orchestra-images.tar"
cleanup() {
  rm -f "$TAR_PATH"
}
trap cleanup EXIT

echo "Saving images: ${IMAGES_TO_LOAD[*]}"
docker save "${IMAGES_TO_LOAD[@]}" -o "$TAR_PATH"

echo "Loading into ${#NODES[@]} node(s): ${NODES[*]}"
for node in "${NODES[@]}"; do
  echo "==> $node"
  docker exec "$node" mkdir -p /orchestra/images
  docker cp "$TAR_PATH" "${node}:${NODE_TAR}"
  docker exec "$node" ctr -n k8s.io images import "$NODE_TAR"
  docker exec "$node" rm -f "$NODE_TAR"
done

echo "Done. Loaded ${IMAGES_TO_LOAD[*]} into: ${NODES[*]}"
