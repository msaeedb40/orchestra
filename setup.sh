#!/usr/bin/env bash
# ──────────────────────────────────────────────────────────────────────
# Orchestra — Master Setup & Bootstrap Script
# 
# One-stop script to validate environment, install dependencies,
# build binaries & container images, configure systemd, and smoke-test.
#
# Usage:
#   ./setup.sh [OPTIONS]
#
# Options:
#   --check         Run preflight checks only
#   --deps          Install missing system dependencies (requires sudo)
#   --build         Build workspace and release binaries
#   --install       Install binaries to ~/.local/bin
#   --daemon        Configure & start orchestrad as systemd user service
#   --smoke-test    Create and destroy a test cluster
#   --install-cni   Install CNI via Helm (scripts/install-cni.sh)
#    --cni <NAME>    CNI provider for --install-cni / --smoke-test (default: cilium)
#   --all           Run complete setup flow (default if no flags given)
#   --no-ebpf       Skip eBPF kernel program build (faster for dev)
#   --daemon-image  Build orchestra-daemon:1.1 container image
#   --mesh-image    Build orchestra-mesh:1.1 container image
#   --with-frr      Include optional FRRouting (bgpd) package in orchestra-mesh image
#   --load-images   Load orchestra-daemon and orchestra-mesh images into nodes (scripts/load-images.sh)
#   --cluster <NAME> Target cluster filter for --load-images
#   --uninstall     Uninstall Orchestra (scripts/uninstall_orchestra.sh)
#   --node-version  Node image version to build (default: 1.37.1, or "all")
#   --debug         Build/install in debug mode instead of release
#   -h, --help      Display this help message
# ──────────────────────────────────────────────────────────────────────
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="${SCRIPT_DIR}"

# ── Colours ──────────────────────────────────────────────────────────
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
NC='\033[0m'

info()    { echo -e "${BOLD}${CYAN}==>${NC} $1"; }
success() { echo -e "${BOLD}${GREEN}==>${NC} $1"; }
warn()    { echo -e "${BOLD}${YELLOW}⚠${NC}  $1"; }
error()   { echo -e "${BOLD}${RED}✗${NC}  $1" >&2; }

# ── Flags ─────────────────────────────────────────────────────────────
DO_CHECK=0
DO_DEPS=0
DO_BUILD=0
DO_INSTALL=0
DO_DAEMON=0
DO_SMOKE=0
DO_INSTALL_CNI=0
DO_EBPF=1
DO_DAEMON_IMAGE=0
DO_MESH_IMAGE=0
DO_MESH_WITH_FRR=0
DO_NODE_IMAGE=0
DO_LOAD_IMAGES=0
CLUSTER_FILTER=""
DO_UNINSTALL=0
BUILD_MODE="release"
NODE_VERSION="1.37.1"
CNI_PROVIDER="cilium"

# If no arguments provided, do full setup
if [[ $# -eq 0 ]]; then
    DO_CHECK=1
    DO_BUILD=1
    DO_INSTALL=1
    DO_DAEMON=1
fi

while [[ $# -gt 0 ]]; do
    case "$1" in
        --check)
            DO_CHECK=1
            shift
            ;;
        --deps)
            DO_DEPS=1
            shift
            ;;
        --build)
            DO_BUILD=1
            shift
            ;;
        --install)
            DO_INSTALL=1
            shift
            ;;
        --daemon)
            DO_DAEMON=1
            shift
            ;;
        --smoke-test)
            DO_SMOKE=1
            shift
            ;;
        --install-cni)
            DO_INSTALL_CNI=1
            shift
            ;;
        --cni)
            CNI_PROVIDER="${2:?--cni requires a value (cilium or calico)}"
            shift 2
            ;;
        --all)
            DO_CHECK=1
            DO_BUILD=1
            DO_INSTALL=1
            DO_DAEMON=1
            DO_SMOKE=1
            shift
            ;;
        --no-ebpf)
            DO_EBPF=0
            shift
            ;;
        --daemon-image)
            DO_DAEMON_IMAGE=1
            shift
            ;;
        --mesh-image)
            DO_MESH_IMAGE=1
            shift
            ;;
        --with-frr)
            DO_MESH_IMAGE=1
            DO_MESH_WITH_FRR=1
            shift
            ;;
        --load-images)
            DO_LOAD_IMAGES=1
            shift
            ;;
        --cluster)
            CLUSTER_FILTER="${2:?--cluster requires a cluster name}"
            shift 2
            ;;
        --uninstall)
            DO_UNINSTALL=1
            shift
            ;;
        --node-version)
            NODE_VERSION="${2:?--node-version requires a value (1.37.1, 1.36.6, 1.35.9, or all)}"
            NODE_VERSION="${NODE_VERSION#v}"
            DO_NODE_IMAGE=1
            shift 2
            ;;
        --debug)
            BUILD_MODE="debug"
            shift
            ;;
        --release)
            BUILD_MODE="release"
            shift
            ;;
        -h|--help)
            sed -ne '/^#/!q;s/^# //;2,$p' "$0" | head -n 29
            exit 0
            ;;
        *)
            error "Unknown option: $1"
            echo "Run './setup.sh --help' for usage."
            exit 1
            ;;
    esac
done

echo -e "${BOLD}${CYAN}"
echo "  ___           _               _             "
echo " / _ \ _ __ ___| |__   ___  ___| |_ _ __ __ _ "
echo "| | | | '__/ __| '_ \ / _ \/ __| __| '__/ _\` |"
echo "| |_| | | | (__| | | |  __/\__ \ |_| | | (_| |"
echo " \___/|_|  \___|_| |_|\___||___/\__|_|  \__,_|"
echo -e "${NC}"
echo -e "Kubernetes Cluster Orchestration Platform — Setup & Bootstrap\n"

# ── 1. Detect Docker Socket ──────────────────────────────────────────
detect_docker() {
    if [ -S "/var/run/docker.sock" ]; then
        export DOCKER_HOST="unix:///var/run/docker.sock"
    elif [ -S "$HOME/.docker/desktop/docker.sock" ]; then
        export DOCKER_HOST="unix://$HOME/.docker/desktop/docker.sock"
    fi
}
detect_docker

# ── 1b. Detect containerd Socket ─────────────────────────────────────
detect_containerd() {
    if [ -n "${CONTAINERD_SOCKET:-}" ] && [ -S "${CONTAINERD_SOCKET}" ]; then
        export CONTAINERD_SOCKET
    elif [ -S "/run/containerd/containerd.sock" ]; then
        export CONTAINERD_SOCKET="/run/containerd/containerd.sock"
    elif [ -S "/var/run/containerd/containerd.sock" ]; then
        export CONTAINERD_SOCKET="/var/run/containerd/containerd.sock"
    fi
}
detect_containerd

build_node_image() {
    if [ -z "${DOCKER_HOST:-}" ] || ! command -v docker &>/dev/null; then
        warn "Docker is not available; skipping node imge build for '${NODE_VERSION}'."
        return 0
    fi
    if [[ "${NODE_VERSION}" == "all" ]]; then
        info "Building all node container images..."
        "${ROOT_DIR}/scripts/build-node-images.sh" all
    elif [[ $DO_NODE_IMAGE -eq 1 ]] || ! docker image inspect "orchestra-node:${NODE_VERSION}" &>/dev/null; then
        info "Building node container image orchestra-node:${NODE_VERSION}..."
        "${ROOT_DIR}/scripts/build-node-images.sh" "${NODE_VERSION}"
    else
        info "Node image orchestra-node:${NODE_VERSION} already present in Docker."
    fi
}

build_daemon_image() {
    if [[ $DO_DAEMON_IMAGE -eq 1 ]]; then
        info "Building daemon container image orchestra-daemon:1.1..."
        "${ROOT_DIR}/scripts/build_orchestra_daemon.sh" --image
    fi
}

build_mesh_image() {
    if [[ $DO_MESH_IMAGE -eq 1 ]]; then
        if [[ $DO_MESH_WITH_FRR -eq 1 ]]; then
            info "Building mesh container image orchestra-mesh:1.1 (with FRR)..."
            "${ROOT_DIR}/scripts/build_mesh.sh" --image --with-frr
        else
            info "Building mesh container image orchestra-mesh:1.1..."
            "${ROOT_DIR}/scripts/build_mesh.sh" --image
        fi
    fi
}

load_images() {
    if [[ $DO_LOAD_IMAGES -eq 1 ]]; then
        info "Loading orchestra-daemon and orchestra-mesh images into node containers..."
        if [[ -n "$CLUSTER_FILTER" ]]; then
            "${ROOT_DIR}/scripts/load-images.sh" --cluster "$CLUSTER_FILTER"
        else
            "${ROOT_DIR}/scripts/load-images.sh"
        fi
        success "Images loaded into node containers."
    fi
}

# ── 1b. Uninstall (early exit) ───────────────────────────────────────
if [[ $DO_UNINSTALL -eq 1 ]]; then
    info "Running Orchestra uninstaller..."
    "${ROOT_DIR}/scripts/uninstall_orchestra.sh"
    exit 0
fi

# ── 2. Dependencies Auto-install ─────────────────────────────────────
if [[ $DO_DEPS -eq 1 ]]; then
    info "Installing system dependencies..."
    if command -v apt-get &>/dev/null; then
        sudo apt-get update
        sudo apt-get install -y \
            protobuf-compiler \
            libelf-dev \
            clang \
            llvm \
            pkg-config \
            libssl-dev \
            iproute2 \
            wireguard-tools \
            build-essential
        success "System dependencies installed."
    else
        warn "Package manager apt-get not found. Please install prerequisites manually."
    fi

    # Ensure bpffs is mounted on /sys/fs/bpf for host eBPF programs
    if ! mount | grep -q "type bpf"; then
        info "Mounting bpffs at /sys/fs/bpf..."
        sudo mkdir -p /sys/fs/bpf
        sudo mount -t bpf bpf /sys/fs/bpf || warn "Could not mount bpffs at /sys/fs/bpf"
    fi

    # Ensure rust nightly is installed
    if command -v rustup &>/dev/null; then
        if ! rustup toolchain list | grep -q nightly; then
            info "Installing Rust nightly toolchain..."
            rustup toolchain install nightly
        fi
    fi
fi

# ── 3. Preflight Checks ──────────────────────────────────────────────
if [[ $DO_CHECK -eq 1 ]]; then
    info "Running preflight environment checks..."
    "${ROOT_DIR}/scripts/preflight.sh"
    success "Preflight checks passed."
fi

# ── 4. Build ─────────────────────────────────────────────────────────
if [[ $DO_BUILD -eq 1 ]]; then
    info "Building Orchestra (mode: ${BUILD_MODE})..."

    cd "${ROOT_DIR}"
    if [[ "$BUILD_MODE" == "release" ]]; then
        info "Compiling release binaries (orchestra, orchestrad, orchestra-mesh)..."
        cargo build --release -p orchestra-cli -p orchestra-daemon
        "${ROOT_DIR}/scripts/build_mesh.sh"
    else
        info "Compiling debug workspace..."
        cargo build --workspace
    fi

    if [[ $DO_EBPF -eq 1 ]]; then
        info "Checking eBPF programs..."
        "${ROOT_DIR}/scripts/build-ebpf.sh"
    else
        info "Skipping eBPF build (--no-ebpf passed)."
    fi

    # Check if node image needs to be built
    if [ -n "${DOCKER_HOST:-}" ] && command -v docker &>/dev/null; then
        build_node_image
        build_daemon_image
        build_mesh_image
    fi

    success "Build completed successfully."
fi

# Allow standalone `./setup.sh --node-version <ver|all>` without requiring --build
if [[ $DO_BUILD -eq 0 && $DO_NODE_IMAGE -eq 1 ]]; then
    build_node_image
fi

# Allow standalone `./setup.sh --daemon-image` without requiring --build
if [[ $DO_BUILD -eq 0 && $DO_DAEMON_IMAGE -eq 1 ]]; then
    build_daemon_image
fi

# Allow standalone `./setup.sh --mesh-image` without requiring --build
if [[ $DO_BUILD -eq 0 && $DO_MESH_IMAGE -eq 1 ]]; then
    build_mesh_image
fi

# Load images into running node containers when --load-images is passed
if [[ $DO_LOAD_IMAGES -eq 1 ]]; then
    load_images
fi

# ── 5. Install ───────────────────────────────────────────────────────
if [[ $DO_INSTALL -eq 1 ]]; then
    info "Installing Orchestra binaries..."
    "${ROOT_DIR}/scripts/install.sh" "${BUILD_MODE}"
    success "Binaries installed."
fi

# ── 6. Daemon (systemd user service) ─────────────────────────────────
if [[ $DO_DAEMON -eq 1 ]]; then
    info "Configuring systemd user service..."
    SYSTEMD_USER_DIR="${HOME}/.config/systemd/user"
    mkdir -p "${SYSTEMD_USER_DIR}"

    cp "${ROOT_DIR}/deployments/systemd/orchestrad-user.service" \
       "${SYSTEMD_USER_DIR}/orchestrad.service"

    # Adjust socket path in service file if not using Docker Desktop
    if [ -S "/var/run/docker.sock" ] && [ ! -S "$HOME/.docker/desktop/docker.sock" ]; then
        sed -i 's|Environment=DOCKER_HOST=.*|Environment=DOCKER_HOST=unix:///var/run/docker.sock|' \
            "${SYSTEMD_USER_DIR}/orchestrad.service"
    fi

    systemctl --user daemon-reload
    systemctl --user enable orchestrad
    systemctl --user restart orchestrad
    loginctl enable-linger "$USER" 2>/dev/null || true

    sleep 2
    if systemctl --user is-active --quiet orchestrad; then
        success "orchestrad systemd user service is running."
    else
        warn "orchestrad service is not running yet. Check: journalctl --user -u orchestrad -n 50"
    fi
fi

# ── 7. Optional CNI Install (Helm) ───────────────────────────────────
if [[ $DO_INSTALL_CNI -eq 1 ]]; then
    info "Installing CNI '${CNI_PROVIDER}' via scripts/install-cni.sh..."
    "${ROOT_DIR}/scripts/install-cni.sh" --cni "${CNI_PROVIDER}"
    success "CNI '${CNI_PROVIDER}' installed."
fi

# ── 8. Smoke Test ────────────────────────────────────────────────────
if [[ $DO_SMOKE -eq 1 ]]; then
    info "Running cluster smoke test..."
    BIN_DIR="${ORCHESTRA_INSTALL_DIR:-$HOME/.local/bin}"
    export PATH="${BIN_DIR}:${PATH}"

    info "Checking daemon health..."
    orchestra system health || true

    TEST_CLUSTER="setup-smoke-test"
    info "Creating test cluster '${TEST_CLUSTER}' (cni=${CNI_PROVIDER})..."
    orchestra cluster create "${TEST_CLUSTER}" --control-plane 1 --workers 1 --cni "${CNI_PROVIDER}" --wait || true

    info "Inspecting cluster and nodes..."
    orchestra cluster list || true
    orchestra node list "${TEST_CLUSTER}" || true

    if command -v docker &>/dev/null \
        && docker image inspect orchestra-daemon:1.1 &>/dev/null \
        && docker image inspect orchestra-mesh:1.1 &>/dev/null; then
        info "Loading local daemon and mesh images into '${TEST_CLUSTER}'..."
        "${ROOT_DIR}/scripts/load-images.sh" --cluster "${TEST_CLUSTER}" || true
    fi

    if command -v helm &>/dev/null && command -v kubectl &>/dev/null; then
        info "Installing CNI '${CNI_PROVIDER}' onto '${TEST_CLUSTER}'..."
        "${ROOT_DIR}/scripts/install-cni.sh" --cni "${CNI_PROVIDER}" --pod-cidr "10.244.0.0/16" || true
    fi

    info "Testing cluster stop/start lifecycle..."
    orchestra cluster stop "${TEST_CLUSTER}" || true
    orchestra cluster start "${TEST_CLUSTER}" || true

    info "Exercising Orchestra Mesh lifecycle..."
    orchestra mesh enable || true
    orchestra mesh init || true
    orchestra mesh join "${TEST_CLUSTER}" || true
    orchestra mesh status || true
    orchestra mesh leave "${TEST_CLUSTER}" || true
    orchestra mesh disable || true

    info "Cleaning up test cluster '${TEST_CLUSTER}'..."
    orchestra cluster delete "${TEST_CLUSTER}" --yes || true
    success "Smoke test completed."
fi

echo ""
success "Orchestra setup finished!"
echo -e "Quick verification command: ${BOLD}orchestra cluster list${NC}"

