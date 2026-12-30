#!/usr/bin/env bash
# Live multi-cluster verification helper for Orchestra Mesh (meshskill.md §20.2).
# Usage:
#   ./scripts/verify_mesh_matrix.sh [namespace] [remote_test_ip]
set -euo pipefail

NAMESPACE="${1:-orchestra-system}"
REMOTE_IP="${2:-}"

echo "=== Orchestra Mesh Live Verification (ns=${NAMESPACE}) ==="

AGENT_POD="$(kubectl get pod -n "${NAMESPACE}" \
  -l app.kubernetes.io/component=mesh-agent \
  -o jsonpath='{.items[0].metadata.name}')"

echo "Agent pod: ${AGENT_POD}"

echo "--- 1. Mesh & MeshVIP CRDs ---"
kubectl get mesh,meshvip -n "${NAMESPACE}" || true

echo "--- 2. WireGuard interface (orch-net0) ---"
kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- wg show orch-net0

echo "--- 3. Dedicated routing table 200 & policy rules ---"
kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- ip rule show | grep -E "lookup 200" || true
kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- ip route show table 200 || true

echo "--- 4. Isolated nftables table (inet orchestra_mesh) ---"
kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- nft list table inet orchestra_mesh || true

echo "--- 5. BPF pin isolation ---"
kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- ls -la /sys/fs/bpf/orchestra/mesh/ 2>/dev/null || echo "(no pins present)"

echo "--- 6. Isolated FRR BGP summary & /bgp snapshot ---"
kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- \
  vtysh --vty_socket /run/orchestra/mesh/frr/vty -c "show bgp summary" || echo "(FRR vtysh socket not active)"
kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- curl -sS http://127.0.0.1:9090/bgp || true
kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- sh -c 'curl -sS http://127.0.0.1:9090/metrics | grep orchestra_mesh_frr_' || true

if [[ -n "${REMOTE_IP}" ]]; then
  echo "--- 7. Cross-cluster connectivity probe to ${REMOTE_IP} ---"
  kubectl exec -n "${NAMESPACE}" "${AGENT_POD}" -- curl -sSI --max-time 5 "http://${REMOTE_IP}" || true
fi

echo "=== Done ==="
