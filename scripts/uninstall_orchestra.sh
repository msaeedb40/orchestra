#!/usr/bin/env bash
# ──────────────────────────────────────────────────────────────────────
# Orchestra — Uninstall Script
#
# Stops and removes the orchestrad systemd user service and installed
# Orchestra binaries. Optionally removes Orchestra-owned data, images,
# and isolated BPF pin directories (never touching Cilium or Calico).
#
# Usage:
#   ./scripts/uninstall_orchestra.sh [OPTIONS]
#
# Options:
#   --purge         Also remove Orchestra data directories and BPF pins
#   --remove-images Also remove Orchestra Docker images (orchestra-mesh, orchestra-daemon)
#   -y, --yes       Skip confirmation prompt
#   -h, --help      Display this help message
# ──────────────────────────────────────────────────────────────────────
set -euo pipefail

BIN_DIR="${ORCHESTRA_INSTALL_DIR:-$HOME/.local/bin}"
SYSTEMD_USER_DIR="${HOME}/.config/systemd/user"
SERVICE_FILE="${SYSTEMD_USER_DIR}/orchestrad.service"
ORCHESTRA_BPF_MESH_DIR="/sys/fs/bpf/orchestra/mesh"

PURGE=0
REMOVE_IMAGES=0
ASSUME_YES=0

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
NC='\033[0m'

info()    { echo -e "${BOLD}${CYAN}==>${NC} $1"; }
success() { echo -e "${BOLD}${GREEN}==>${NC} $1"; }
warn()    { echo -e "${BOLD}${YELLOW}⚠${NC}  $1"; }

while [[ $# -gt 0 ]]; do
    case "$1" in
        --purge)
            PURGE=1
            shift
            ;;
        --remove-images)
            REMOVE_IMAGES=1
            shift
            ;;
        -y|--yes)
            ASSUME_YES=1
            shift
            ;;
        -h|--help)
            sed -ne '/^#/!q;s/^# //;2,$p' "$0"
            exit 0
            ;;
        *)
            echo -e "${RED}Unknown option:${NC} $1" >&2
            echo "Run '$0 --help' for usage." >&2
            exit 1
            ;;
    esac
done

if [[ $ASSUME_YES -ne 1 ]]; then
    echo "This will uninstall Orchestra from:"
    echo "  - systemd user service: ${SERVICE_FILE}"
    echo "  - binaries in:          ${BIN_DIR} (orchestra, orchestrad, orchestra-mesh)"
    if [[ $PURGE -eq 1 ]]; then
        echo "  - data/BPF pins:        ~/.local/share/orchestra, ${ORCHESTRA_BPF_MESH_DIR}"
    fi
    if [[ $REMOVE_IMAGES -eq 1 ]]; then
        echo "  - Docker images:        orchestra-mesh, orchestra-daemon"
    fi
    read -r -p "Continue? [y/N] " reply
    if [[ ! "$reply" =~ ^[Yy]$ ]]; then
        info "Uninstall cancelled."
        exit 0
    fi
fi

# 1. Stop and disable systemd user service
if command -v systemctl &>/dev/null; then
    if systemctl --user list-unit-files orchestrad.service &>/dev/null; then
        info "Stopping and disabling orchestrad systemd user service..."
        systemctl --user stop orchestrad 2>/dev/null || true
        systemctl --user disable orchestrad 2>/dev/null || true
    fi
fi

if [[ -f "${SERVICE_FILE}" ]]; then
    info "Removing ${SERVICE_FILE}..."
    rm -f "${SERVICE_FILE}"
    if command -v systemctl &>/dev/null; then
        systemctl --user daemon-reload 2>/dev/null || true
    fi
fi

# 2. Remove installed binaries
for bin in orchestra orchestrad orchestra-mesh; do
    if [[ -f "${BIN_DIR}/${bin}" ]]; then
        info "Removing ${BIN_DIR}/${bin}..."
        rm -f "${BIN_DIR}/${bin}"
    fi
done

# 3. Optional data & isolated Orchestra BPF pin cleanup
if [[ $PURGE -eq 1 ]]; then
    if [[ -d "${HOME}/.local/share/orchestra" ]]; then
        info "Removing ${HOME}/.local/share/orchestra..."
        rm -rf "${HOME}/.local/share/orchestra"
    fi

    # Only remove Orchestra-owned BPF pins; never touch /sys/fs/bpf/cilium or /sys/fs/bpf/calico.
    if [[ -d "${ORCHESTRA_BPF_MESH_DIR}" ]]; then
        info "Removing Orchestra Mesh BPF pins (${ORCHESTRA_BPF_MESH_DIR})..."
        if [[ -w "${ORCHESTRA_BPF_MESH_DIR}" ]]; then
            rm -rf "${ORCHESTRA_BPF_MESH_DIR}"
        elif command -v sudo &>/dev/null; then
            sudo rm -rf "${ORCHESTRA_BPF_MESH_DIR}" || warn "Could not remove ${ORCHESTRA_BPF_MESH_DIR}"
        else
            warn "Insufficient permissions to remove ${ORCHESTRA_BPF_MESH_DIR}"
        fi
    fi
fi

# 4. Optional Docker image removal
if [[ $REMOVE_IMAGES -eq 1 ]] && command -v docker &>/dev/null; then
    for repo in orchestra-mesh orchestra-daemon; do
        imgs=$(docker images --format '{{.Repository}}:{{.Tag}}' "${repo}" 2>/dev/null || true)
        if [[ -n "${imgs}" ]]; then
            info "Removing Docker images for ${repo}..."
            while IFS= read -r img; do
                docker rmi "${img}" 2>/dev/null || warn "Could not remove image ${img}"
            done <<< "${imgs}"
        fi
    done
fi

success "Orchestra uninstall completed."
