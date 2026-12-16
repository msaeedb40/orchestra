#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
# Release Matrix:
# orchestra-node:1.37.1  -> images/orchestra-node-v1.37.1
# orchestra-node:1.36.6  -> images/orchestra-node-v1.36.6
# orchestra-node:1.35.9  -> images/orchestra-node-v1.35.9

declare -A K8S_VERSIONS=(
    ["1.37.1"]="v1.37.1"
    ["1.36.6"]="v1.36.6"
    ["1.35.9"]="v1.35.9"
)

TARGET_VERSION="${1:-all}"

build_image() {
    local tag="$1"
    local k8s_ver="$2"
    local image_dir="${ROOT_DIR}/images/orchestra-node-${k8s_ver}"
    echo "==> Building orchestra-node:${tag} for Kubernetes ${k8s_ver}..."
    
    
    # case choose node image 
    case "${k8s_ver}" in
        "v1.37.1")
            image_dir="${ROOT_DIR}/images/orchestra-node-v1.37.1"
            ;;"v1.36.6")
            image_dir="${ROOT_DIR}/images/orchestra-node-v1.36.6"
            ;;
        "v1.35.9")
            image_dir="${ROOT_DIR}/images/orchestra-node-v1.35.9"
            ;;
        *)  
            echo "Error: Unknown Kubernetes version tag '${k8s_ver}'"  
            echo "Supported version tags: ${!K8S_VERSIONS[*]}"   
            exit 1    
            ;;
    esac  


    docker build \
        --build-arg KUBERNETES_VERSION="${k8s_ver}" \
        -t "orchestra-node:${tag}" \
        "${image_dir}"
    echo "==> Successfully built orchestra-node:${tag}"
}


 

if [ "${TARGET_VERSION}" = "all" ]; then
    for tag in "${!K8S_VERSIONS[@]}"; do
        build_image "${tag}" "${K8S_VERSIONS[$tag]}"
    done
else
    if [[ -n "${K8S_VERSIONS[$TARGET_VERSION]:-}" ]]; then
        build_image "${TARGET_VERSION}" "${K8S_VERSIONS[$TARGET_VERSION]}"
    else
        echo "Error: Unknown version tag '${TARGET_VERSION}'"
        echo "Supported version tags: ${!K8S_VERSIONS[*]}"
        exit 1
    fi
fi

