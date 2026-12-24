# Orchestra Observability — Gateway API v1.7.0 TLS Setup

These manifests replace legacy Kubernetes `Ingress` with **Gateway API v1.7.0** (`gateway.networking.k8s.io/v1`) and TLS termination via `certificateRefs`.

## Files
- `certificate.yaml` — `cert-manager.io/v1` `Certificate` producing Secret `orchestra-observability-tls` (ECDSA P-256).
- `gateway.yaml` — `Gateway` with HTTP redirect listener (80) and TLS-terminating HTTPS listeners (443) for UI and gRPC API hostnames.
- `httproute.yaml` — HTTP→HTTPS 301 redirect + routing for `/` (Angular UI) and `/api/`, `/healthz`, `/readyz` (`orchestra-backend:8081`).
- `grpcroute.yaml` — `GRPCRoute` for `orchestra.*` and `observability.*` services (`orchestra-backend:50052`).
- `referencegrant.yaml` — Optional cross-namespace `ReferenceGrant` if the TLS Secret lives outside `orchestra-observability`.

## Quick Start
```bash
# 1. Install Gateway API v1.7.0 standard CRDs (if not already installed)
kubectl apply --server-side -f https://github.com/kubernetes-sigs/gateway-api/releases/download/v1.7.0/standard-install.yaml

# 2. Ensure namespace exists
kubectl create namespace orchestra-observability --dry-run=client -o yaml | kubectl apply -f -

# 3. Option A: Use cert-manager
kubectl apply -f certificate.yaml

#    Option B: Create TLS Secret directly from existing cert/key
# kubectl create secret tls orchestra-observability-tls \
#   --namespace orchestra-observability \
#   --cert=tls.crt --key=tls.key

# 4. Apply Gateway and routes
kubectl apply -f gateway.yaml -f httproute.yaml -f grpcroute.yaml

# 5. Verify Gateway & TLS listener status
kubectl get gateway orchestra-observability-gateway -n orchestra-observability -o yaml
```

> **Note:** Uses Envoy Gateway (`spec.gatewayClassName: eg`) so the same Gateway API v1.7.0 configuration works uniformly across **Cilium**, **Calico**, and **orchestra-ebpf-ui** without introducing a second CNI.
