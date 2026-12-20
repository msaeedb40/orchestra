#!/usr/bin/env bash
set -euo pipefail

# Install Cilium (default) or Calico (eBPF) CNI into an Orchestra Kubernetes cluster via Helm.
# Usage:
#   ./scripts/install-cni.sh [cilium|calico] [OPTIONS]
#   ./scripts/install-cni.sh --cni calico --k8s-host 172.24.0.4 --pod-cidr 10.8.0.0/16

CNI="cilium"
K8S_HOST=""
K8S_PORT="6443"
POD_CIDR=""
SERVICE_CIDR=""
CILIUM_VERSION="1.20.6"
CALICO_VERSION="v3.33.1"
VALUES_FILE=""

usage() {
    cat <<'EOF'
Usage: install-cni.sh [cilium|calico] [OPTIONS]

Install Cilium (default) or Calico (eBPF mode) via Helm on a kube-proxy-less Orchestra cluster.

Options:
  --cni <cilium|calico>      CNI provider to install (default: cilium)
  --k8s-host <IP>            Control-plane node IP (auto-detected via kubectl if omitted)
  --k8s-port <PORT>          Kubernetes API server port (default: 6443)
  --pod-cidr <CIDR>          Pod CIDR (optional, e.g. 10.244.0.0/16 or 10.8.0.0/16)
  --service-cidr <CIDR>      Service ClusterIP CIDR (default: 10.96.0.0/12)
  --cilium-version <VER>     Cilium Helm chart version (default: 1.20.5)
  --calico-version <VER>     Calico Helm chart version (default: v3.33.1)
  -f, --values <FILE>        Custom Helm values YAML file
  -h, --help                 Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        cilium|calico)
            CNI="$1"
            shift
            ;;
        --cni)
            CNI="${2:?--cni requires a value (cilium or calico)}"
            shift 2
            ;;
        --k8s-host)
            K8S_HOST="${2:?--k8s-host requires an IP}"
            shift 2
            ;;
        --k8s-port)
            K8S_PORT="${2:?--k8s-port requires a port}"
            shift 2
            ;;
        --pod-cidr)
            POD_CIDR="${2:?--pod-cidr requires a CIDR}"
            shift 2
            ;;
        --service-cidr)
            SERVICE_CIDR="${2:?--service-cidr requires a CIDR}"
            shift 2
            ;;
        --cilium-version)
            CILIUM_VERSION="${2:?--cilium-version requires a version}"
            shift 2
            ;;
        --calico-version)
            CALICO_VERSION="${2:?--calico-version requires a version}"
            shift 2
            ;;
        -f|--values)
            VALUES_FILE="${2:?--values requires a file path}"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Error: Unknown argument '$1'" >&2
            usage
            exit 1
            ;;
    esac
done

validate_ipv4_cidr() {
    local cidr="$1"
    local label="$2"
    if [[ -n "$cidr" ]] && ! [[ "$cidr" =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}/([0-9]|[12][0-9]|3[0-2])$ ]]; then
        echo "Error: Invalid ${label} '${cidr}'." >&2
        exit 1
    fi
}

prompt_pod_cidr() {
    local default_cidr="10.244.0.0/16"

    if [[ -z "$POD_CIDR" && -t 0 ]]; then
        read -r -p "Enter Pod CIDR [${default_cidr}]: " input_cidr
        POD_CIDR="${input_cidr:-$default_cidr}"
    fi

    validate_ipv4_cidr "$POD_CIDR" "Pod CIDR"
}

prompt_service_cidr() {
    local default_cidr="10.96.0.0/12"

    if [[ -z "$SERVICE_CIDR" && -t 0 ]]; then
        read -r -p "Enter Service CIDR [${default_cidr}]: " input_cidr
        SERVICE_CIDR="${input_cidr:-$default_cidr}"
    fi

    validate_ipv4_cidr "$SERVICE_CIDR" "Service CIDR"
}

for bin in helm kubectl; do
    if ! command -v "$bin" >/dev/null 2>&1; then
        echo "Error: Required tool '$bin' not found in PATH." >&2
        exit 1
    fi
done

prompt_pod_cidr
prompt_service_cidr

if [[ -z "$K8S_HOST" ]]; then
    K8S_HOST="$(kubectl get nodes -l node-role.kubernetes.io/control-plane -o jsonpath='{.items[0].status.addresses[?(@.type=="InternalIP")].address}' 2>/dev/null || true)"
    if [[ -z "$K8S_HOST" ]]; then
        K8S_HOST="$(kubectl get nodes -o jsonpath='{.items[0].status.addresses[?(@.type=="InternalIP")].address}' 2>/dev/null || true)"
    fi
fi

if [[ -z "$K8S_HOST" ]]; then
    echo "Error: Could not auto-detect control-plane IP. Pass --k8s-host <IP>." >&2
    exit 1
fi

echo "==> Installing CNI '${CNI}' via Helm (API endpoint: ${K8S_HOST}:${K8S_PORT})..."

case "$CNI" in
    cilium)
        helm repo add cilium https://helm.cilium.io >/dev/null 2>&1 || true
        helm repo update cilium

        HELM_ARGS=(
            upgrade --install cilium cilium/cilium
            --version "${CILIUM_VERSION}"
            --namespace kube-system
            --set kubeProxyReplacement=true
            --set k8sServiceHost="${K8S_HOST}"
            --set k8sServicePort="${K8S_PORT}"
        )
        if [[ -n "$POD_CIDR" ]]; then
            HELM_ARGS+=(--set "ipam.operator.clusterPoolIPv4PodCIDRList[0]=${POD_CIDR}")
        fi
        if [[ -n "$VALUES_FILE" ]]; then
            HELM_ARGS+=(-f "${VALUES_FILE}")
        fi

        helm "${HELM_ARGS[@]}"
        echo "==> Cilium installed. Verify with: kubectl get pods -n kube-system"
        ;;

    calico)
        helm repo add projectcalico https://docs.tigera.io/calico/charts >/dev/null 2>&1 || true
        helm repo update projectcalico

        CRD_V1_ARGS=(template calico-crds projectcalico/crd.projectcalico.org.v1)
        CRD_V3_ARGS=(template calico-crds-v3 projectcalico/projectcalico.org.v3 --api-versions admissionregistration.k8s.io/v1/MutatingAdmissionPolicy)
        HELM_ARGS=(
            upgrade --install calico projectcalico/tigera-operator
            --namespace tigera-operator
            --create-namespace
            --set installation.calicoNetwork.linuxDataplane=BPF
        )
        if [[ -n "$CALICO_VERSION" ]]; then
            CRD_V1_ARGS+=(--version "${CALICO_VERSION}")
            CRD_V3_ARGS+=(--version "${CALICO_VERSION}")
            HELM_ARGS+=(--version "${CALICO_VERSION}")
        fi
        if [[ -n "$POD_CIDR" ]]; then
            HELM_ARGS+=(--set "installation.calicoNetwork.ipPools[0].cidr=${POD_CIDR}")
        fi
        if [[ -n "$VALUES_FILE" ]]; then
            HELM_ARGS+=(-f "${VALUES_FILE}")
        fi

        # Starting with Calico v3.32+, CRDs live in separate charts (crd.projectcalico.org.v1 / projectcalico.org.v3).
        helm "${CRD_V1_ARGS[@]}" | kubectl apply --server-side --force-conflicts -f -
        helm "${CRD_V3_ARGS[@]}" | kubectl apply --server-side --force-conflicts -f - || true
        helm "${HELM_ARGS[@]}"

        # Orchestra runs without kube-proxy, so point tigera-operator and Calico directly at the API server.
        kubectl set env -n tigera-operator deployment/tigera-operator \
            KUBERNETES_SERVICE_HOST="${K8S_HOST}" \
            KUBERNETES_SERVICE_PORT="${K8S_PORT}"

        kubectl apply -f - <<EOF
apiVersion: v1
kind: ConfigMap
metadata:
  name: kubernetes-services-endpoint
  namespace: tigera-operator
data:
  KUBERNETES_SERVICE_HOST: "${K8S_HOST}"
  KUBERNETES_SERVICE_PORT: "${K8S_PORT}"
EOF

        kubectl patch installation default --type=merge -p \
            '{"spec":{"calicoNetwork":{"linuxDataplane":"BPF"}}}' >/dev/null 2>&1 || true

        echo "==> Calico (eBPF) installed. Verify with: kubectl get pods -n tigera-operator -n calico-system"
        if [[ -t 0 && -t 1 ]]; then
            watch kubectl get pods -n calico-system
        fi
        ;;

    *)
        echo "Error: Unsupported CNI '${CNI}'. Choose 'cilium' or 'calico'." >&2
        exit 1
        ;;
esac
