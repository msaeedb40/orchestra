# Orchestra

<div align="center">

<img src="orchestra.jpeg" alt="Orchestra Logo" width="380" style="border-radius: 12px; box-shadow: 0 8px 24px rgba(0,0,0,0.3); margin-bottom: 16px;">

### High-Performance, eBPF-Powered Kubernetes Cluster Orchestration in Rust

[![CI](https://github.com/msaeedb40/orchestra/actions/workflows/ci.yml/badge.svg)](https://github.com/msaeedb40/orchestra/actions/workflows/ci.yml)
[![Tests](https://github.com/msaeedb40/orchestra/actions/workflows/test.yml/badge.svg)](https://github.com/msaeedb40/orchestra/actions/workflows/test.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.99.1%2B-orange.svg)](https://www.rust-lang.org)
[![Kubernetes](https://img.shields.io/badge/k8s-v1.35--v1.37-326ce5.svg)](https://kubernetes.io)

</div>

---

**Orchestra** is a production-grade Kubernetes cluster orchestrator written in 100% safe, idiomatic Rust. It provisions and manages multi-node Kubernetes clusters inside Docker containers without `kube-proxy`, using **Cilium** (`kubeProxyReplacement=true`, `kubeProxyMode=none`) or **Calico** with Orchestra's in-kernel eBPF XDP/TC service dataplane.

---

## Key Features

- **Rust-First Architecture**: Zero garbage collection, predictable memory safety, and high-concurrency async I/O via Tokio and Tonic.
- **Cilium eBPF CNI (Default)**: Provisions clusters with `--skip-phases=addon/kube-proxy` and `kubeProxyReplacement=true` for native eBPF routing and socket-level service load balancing.
- **In-Kernel eBPF Service Dataplane**: XDP and TC `clsact` hooks with 5-tuple connection-tracking and DNAT (compatible with Calico).
- **Multi-Version Kubernetes Engine**: OCI node images with `containerd v2.4.3`, `runc`, `systemd`, and `kubeadm` across **v1.35 – v1.37**.
- **CNI Flexibility**: Supports **Cilium** (default, `kubeProxyReplacement=true`) and **Calico** (`none`, `cni`, or `orchestra` eBPF proxy mode), with strict eBPF program ownership isolation.
- **Orchestra Mesh (Multi-Cluster)**: Independent, CNI-agnostic WireGuard + eBPF multi-cluster networking connecting Cilium and Calico clusters with global service discovery (`<service>.<namespace>.mesh.local`).
- **Dynamic Subnet Allocation**: Automatically selects the first available `/16` block in `172.16–172.31` — no manual subnet configuration needed.
- **Hardened Container Security**: Seccomp-BPF profiles, cgroups v2 validation, namespace auditing, and gRPC RBAC.
- **Observability Built-In**: Prometheus metrics, OpenTelemetry tracing, real-time event streaming, and JSON diagnostics.
- **Enterprise Persistence**: SQLite with foreign-key cascades, operation journals, reconciliation checkpoints, and desired-state recovery.

---

## Architecture Overview

```
                           ┌───────────────────────┐
                           │     orchestra CLI     │
                           └───────────┬───────────┘
                                       │ gRPC / Unix Socket
                                       ▼
                           ┌───────────────────────┐
                           │   orchestrad Daemon   │
                           │  (Reconciliation Loop)│
                           └───────────┬───────────┘
                                       │
        ┌──────────────────────────────┼──────────────────────────────┐
        ▼                              ▼                              ▼
┌───────────────────┐        ┌───────────────────┐        ┌───────────────────┐
│ orchestra-runtime │        │ orchestra-k8s     │        │  orchestra-ebpf   │
│ (Docker Engine)   │        │ (kubeadm + CNI)   │        │ (XDP/TC Dataplane)│
└───────────────────┘        └───────────────────┘        └───────────────────┘
        │                              │                              │
        └──────────────────────────────┼──────────────────────────────┘
                                       ▼
                           ┌───────────────────────┐
                           │   orchestra-network   │
                           │ (Cilium/Calico + IPAM)│
                           └───────────┬───────────┘
                                       │
                                       ▼
                           ┌───────────────────────┐
                           │    orchestra-mesh     │
                           │ (Multi-Cluster Mesh)  │
                           └───────────┬───────────┘
                                       │
                                       ▼
                           ┌───────────────────────┐
                           │   orchestra-storage   │
                           │   (SQLite Engine)     │
                           └───────────────────────┘
```

For full architectural details, see the [Architecture Documentation](docs/architecture/overview.md).

---

## Quickstart

### One-command setup

```bash
git clone https://github.com/msaeedb40/orchestra.git
cd orchestra

# Preflight check → build → install → start systemd service
./setup.sh
```

`setup.sh` validates your environment, compiles release binaries, installs them to `~/.local/bin`, and configures `orchestrad` as a systemd user service (`After=containerd.service docker.service`). Both systemd units (`orchestrad.service` and `orchestrad-user.service`) default to `containerd` (`/run/containerd/containerd.sock`, then `/var/run/containerd/containerd.sock`) and fall back cleanly to Docker (`~/.docker/desktop/docker.sock` for user service, `/var/run/docker.sock` for both) without socket conflicts. Override with `ORCHESTRA_RUNTIME_PROVIDER=containerd|docker`.

### Step-by-step

```bash
./setup.sh --check          # Validate system requirements
./setup.sh --deps           # Install system packages (needs sudo)
./setup.sh --build          # Build workspace + node images
./setup.sh --node-version 1.37.1  # Build a specific node image (1.37.1, 1.36.6, 1.35.9, or all)
./setup.sh --daemon-image   # Build orchestra-daemon:1.1 from Dockerfile.daemon
./setup.sh --mesh-image     # Build orchestra-mesh:1.1 from Dockerfile.mesh
./setup.sh --load-images    # Load daemon & mesh images into node containers
./setup.sh --install        # Install binaries to ~/.local/bin
./setup.sh --daemon         # Configure & start orchestrad as systemd user service
./setup.sh --smoke-test     # Run full smoke test (health, create, stop/start, mesh, delete)
```

### Verify

```bash
systemctl --user status orchestrad
orchestra system ping
# → OK: pong
```

---

## Provision a Kubernetes Cluster

```bash
# Create a cluster with Cilium CNI (kubeProxyReplacement=true, proxy-mode=none)
orchestra cluster create my-cluster \
  --kubernetes-version v1.37.1 \
  --control-plane 1 \
  --workers 2 \
  --cni cilium \
  --proxy-mode none

# Watch status
orchestra cluster get my-cluster

# List nodes
orchestra node list my-cluster

# Stop / start all node containers in parallel (start reloads systemd & restarts kubelet)
orchestra cluster stop my-cluster
orchestra cluster start my-cluster

# Inspect eBPF dataplane
orchestra ebpf status
```

---

## Declarative Configuration

Clusters can be declared using standard YAML manifests:

```yaml
apiVersion: orchestra.io/v1alpha1
kind: Cluster
metadata:
  name: prod-cluster
spec:
  kubernetes_version: v1.37.1
  nodes:
    control_plane:
      count: 1
      image: orchestra-node:1.37.1
    workers:
      count: 3
      image: orchestra-node:1.37.1
  network:
    cni: cilium             # Cilium CNI with kubeProxyReplacement=true (default)
    service_proxy: none     # kube-proxy skipped (--skip-phases=addon/kube-proxy)
    pod_cidr: 10.244.0.0/16
    service_cidr: 10.96.0.0/12
  ebpf:
    enabled: true
  observability:
    enabled: true
    log_level: info
  security:
    enabled: true
```

```bash
orchestra cluster create prod-cluster --config prod-cluster.yaml
```

See [Configuration Schema Reference](docs/configuration/schema.md) for all fields.

---

## CNI Options

| CNI | Mode | Best For |
|-----|------|----------|
| `cilium` *(default)* | eBPF native | High-throughput native eBPF routing (`kubeProxyReplacement=true`, `--proxy-mode none` or `cni`) |
| `calico` | BGP / eBPF | Enterprise network policy & eBPF (`--proxy-mode none`, `cni`, or `orchestra`) |

Install the selected CNI onto a running cluster via Helm:

```bash
./scripts/install-cni.sh cilium   # or: ./scripts/install-cni.sh calico
```

---

## Orchestra Mesh (Multi-Cluster Networking)

Connect heterogeneous Cilium and Calico clusters independently over WireGuard tunnels, native BGP, isolated Linux table/rule `200`, and eBPF hooks:

```bash
# CLI lifecycle
orchestra mesh enable
orchestra mesh init
orchestra mesh join cluster-a
orchestra mesh join cluster-b
orchestra mesh leave cluster-b   # hidden aliases: deJoin, dejoin
orchestra mesh status
orchestra mesh services list
orchestra mesh routes list
orchestra mesh connectivity status
```

Deploy the least-privilege `orchestra-mesh-agent` `DaemonSet` and `Mesh` CRD (`mesh.orchestra.io/v1alpha1`) per cluster:

```bash
# Build runtime images (Dockerfile.daemon / Dockerfile.mesh)
./scripts/build_orchestra_daemon.sh --image
./scripts/build_mesh.sh --image

# Load orchestra-daemon:1.1 and orchestra-mesh:1.1 into node containers
./scripts/load-images.sh --cluster mycluster0

# Install on a Cilium or Calico cluster
helm upgrade --install orchestra ./deployments/kubernetes/orchestra \
  -n orchestra-system --create-namespace \
  -f ./deployments/kubernetes/mesh-values.yaml \
  --set mesh.agent.clusterName=mycluster0 \
  --set mesh.agent.cni=cilium   # or calico

# Apply Mesh & MeshVIP CRs (reconciled into meshes/status & cross-cluster VIP pool)
kubectl apply -f ./mymesh.yaml
kubectl apply -f ./mymeshvip.yaml
```

- **containerd Socket Mount & Lazy Docker Fallback**: Helm mounts `/run/containerd/containerd.sock` (`containerd.enabled: true`) into both `orchestrad` and `orchestra-mesh-agent` and exposes `CONTAINERD_SOCKET`. Set `--set docker.mode=none` for in-cluster `containerd`-only nodes (`orchestrad` starts in mesh-only mode via `DockerClient::connect_lazy()`).
- **BGP & WireGuard Enabled**: Both WireGuard (`orch-net0` default, UDP `51820`) and native Rust BGP (single TCP `179` listener, `spec.routing.bgp.localASN`/`peerASN`, default `64512`/`64513`) are enabled by default in Helm values and established on `join_cluster`. `orchestra-mesh-agent` syncs `localASN` from the `Mesh` CR's `spec.routing.bgp.localASN` when `ORCHESTRA_MESH_BGP_LOCAL_ASN` is not set. Set `endpoint.publicKey` (or `ORCHESTRA_PEER_<NAME>_PUBKEY`) for WireGuard peer handshakes.
- **MeshVIP CRD**: `meshvips.mesh.orchestra.io/v1alpha1` (`mvip`) manages shared IPv4 VIP pools (`CIDR` or `start-end` ranges) for `orchestra-system` services across clusters. `orchestra-mesh-agent` reconciles `MeshVIP` CRs live and patches `meshvips/status`. Inspect all CRD fields with `kubectl explain mesh.spec` and `kubectl explain meshvip.spec`.
- **Observability**: The agent exposes Prometheus metrics at `:9090/metrics`, health at `:9090/healthz`, and structured audit logs (`orchestra_mesh::audit`).
- **eBPF & Hook Isolation**: Pins strictly under `/sys/fs/bpf/orchestra/mesh/` and probes XDP/TC hooks before attaching to avoid disturbing Cilium or Calico.
- **Optional Community Mesh**: Provider-mesh federation (`community_mesh`) is available for existing Cilium Cluster Mesh / Calico multi-cluster domains and is **disabled by default** (`community_mesh.enabled: false`).

---

## Node Image Matrix

| Image Tag | Kubernetes Version |
|-----------|-------------------|
| `orchestra-node:1.37.1` | v1.37.1 |
| `orchestra-node:1.36.6` | v1.36.6 |
| `orchestra-node:1.35.9` | v1.35.9 |

```bash
# Build all versions
./scripts/build-node-images.sh

# Build a specific version
./scripts/build-node-images.sh 1.37.1
```

---

## Deployment Options

### systemd user service (recommended for local dev)

```bash
./setup.sh --daemon
systemctl --user status orchestrad
journalctl --user -u orchestrad -f
```

### Docker Compose

```bash
# Standard Docker socket
docker compose -f deployments/docker/docker-compose.yml up -d

# Docker Desktop
docker compose -f deployments/docker/docker-compose.yml --profile docker-desktop up -d
```

### Helm (management Kubernetes cluster)

```bash
# Install from published Helm repo (no repo clone needed)
helm repo add orchestra https://msaeedb40.github.io/orchestra/
helm repo update
helm upgrade --install orchestra orchestra/orchestra \
  -n orchestra-system --create-namespace

# Or install from a local clone
helm install orchestra deployments/kubernetes/orchestra/ \
  -n orchestra-system --create-namespace
kubectl -n orchestra-system port-forward svc/orchestra 50051:50051
```

See [Helm Deployment Guide](docs/user-guide/helm-deployment.md) for full configuration.

---

## Testing & Quality Assurance

```bash
# Run unit, integration, and E2E tests across the workspace
./scripts/test.sh

# Formatting and strict Clippy linting (both workspaces)
./scripts/lint.sh

# Run Criterion benchmarks
cargo bench -p orchestra-benchmarks -- --test

# Preflight environment check
./scripts/preflight.sh
```

---

## Documentation

| Guide | Description |
|-------|-------------|
| [Quickstart Guide](docs/user-guide/quickstart.md) | Build, install, create first cluster |
| [CLI Reference](docs/user-guide/cli-reference.md) | All commands, flags, and exit codes |
| [CNI Integration](docs/user-guide/cni-integration.md) | Cilium (`kubeProxyReplacement=true`) & Calico |
| [Configuration Schema](docs/configuration/schema.md) | Full YAML/TOML field reference |
| [Helm Deployment](docs/user-guide/helm-deployment.md) | Deploy into an existing K8s cluster |
| [Developer Setup](docs/development/setup.md) | Build from source, testing, IDE setup |
| [Architecture Overview](docs/architecture/overview.md) | Crate hierarchy and subsystem design |
| [eBPF Dataplane](docs/architecture/ebpf-dataplane.md) | XDP/TC hooks, BPF maps, conntrack |
| [Security Model](docs/architecture/security-model.md) | Capabilities, seccomp, RBAC |

---

## License

Orchestra is licensed under the [Apache License, Version 2.0](LICENSE).
