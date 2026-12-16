#!/usr/bin/env bash
set -euo pipefail

K8S_HOST="${1:-$(kubectl get nodes -l node-role.kubernetes.io/control-plane -o jsonpath='{.items[0].status.addresses[?(@.type=="InternalIP")].address}' 2>/dev/null || echo "172.24.0.2")}"
K8S_PORT="${2:-6443}"
CALICO_VERSION="${CALICO_VERSION:-v3.33.1}"
VALUES_FILE="${VALUES_FILE:-values.yaml}"

helm repo add projectcalico https://docs.tigera.io/calico/charts >/dev/null 2>&1 || true
helm repo update projectcalico

# Calico v3.32+ ships CRDs in a separate chart
helm template calico-crds projectcalico/crd.projectcalico.org.v1 --version "${CALICO_VERSION}" \
  | kubectl apply --server-side --force-conflicts -f -

HELM_ARGS=(
  upgrade --install calico projectcalico/tigera-operator
  --version "${CALICO_VERSION}"
  --namespace tigera-operator
  --create-namespace
)
if [[ -f "${VALUES_FILE}" ]]; then
  HELM_ARGS+=(-f "${VALUES_FILE}")
fi

helm "${HELM_ARGS[@]}"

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
  '{"spec":{"calicoNetwork":{"linuxDataplane":"BPF"}}}'
