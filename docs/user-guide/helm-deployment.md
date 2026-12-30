# Deploying Orchestra with Helm

Orchestra's Helm chart deploys the `orchestrad` daemon into an existing Kubernetes cluster (the "management cluster"), from which it manages external Docker hosts to provision Orchestra-controlled Kubernetes clusters.

## Architecture

```
Management Kubernetes Cluster
├── orchestrad (Pod)
│   ├── Persistent Volume (SQLite DB)
│   ├── ConfigMap (env vars)
│   └── Service (gRPC :50051)
│
└── Reaches out to Docker Engine
    └── Provisions orchestra-node containers
        └── Managed Kubernetes Clusters
```

## Prerequisites

- Helm 3.x
- An existing Kubernetes cluster (management plane)
- Docker Engine accessible from the Orchestra pod (socket mount or TCP)

## Install

```bash
# Option 1: Install from published Helm repo (no repo clone required)
helm repo add orchestra https://msaeedb40.github.io/orchestra/
helm repo update
helm upgrade --install orchestra orchestra/orchestra \
  -n orchestra-system --create-namespace

# Option 2: Install from a GitHub Release chart package (no repo clone required)
helm upgrade --install orchestra \
  https://github.com/msaeedb40/orchestra/releases/download/v1.2.6/orchestra-1.2.6.tgz \
  -n orchestra-system --create-namespace \
  -f https://github.com/msaeedb40/orchestra/releases/download/v1.2.6/mesh-values.yaml

# Option 3: From a local clone
cd deployments/kubernetes/orchestra

# Default install (Docker + containerd socket mounts, 10Gi PVC)
helm install orchestra . -n orchestra --create-namespace

# Custom values
helm install orchestra . -n orchestra --create-namespace \
  --set image.tag=1.1 \
  --set daemon.logLevel="debug" \
  --set persistence.size=20Gi
```

## Configuration

Key `values.yaml` options:

### Docker Connection Mode

```yaml
# Option 1: Bind-mount the host Docker socket (single-node / dev)
docker:
  mode: socket
  socketPath: /var/run/docker.sock

# Option 2: Remote Docker TCP (production multi-host)
docker:
  mode: tcp
  tcpHost: "tcp://192.168.1.50:2376"
  tlsVerify: true
  tlsSecretName: docker-tls-certs

# Option 3: containerd / mesh-only mode (in-cluster nodes without /var/run/docker.sock)
docker:
  mode: none
```

### Persistence

```yaml
persistence:
  enabled: true        # Disable for ephemeral/CI use
  storageClass: ""     # Uses cluster default if empty (or bind a static PV with nodeAffinity)
  size: 10Gi
```

### containerd Socket Mount

By default, Orchestra mounts the host `containerd` socket as a `hostPath` (`type: Socket`) volume into both `orchestrad` and `orchestra-mesh-agent`, and exports `CONTAINERD_SOCKET`:

```yaml
containerd:
  enabled: true
  socketPath: "/run/containerd/containerd.sock"
```

### eBPF Host Mounts

```yaml
ebpf:
  enabled: true        # Mounts /sys/fs/bpf and /lib/modules
```

### Resources

```yaml
resources:
  limits:
    cpu: 2000m
    memory: 2Gi
  requests:
    cpu: 250m
    memory: 256Mi
```

## Verify Installation

```bash
# Wait for DaemonSet
kubectl -n orchestra rollout status daemonset/orchestra

# Forward gRPC port
kubectl -n orchestra port-forward svc/orchestra 50051:50051 &

# Test connectivity
orchestra system ping
orchestra cluster list
```

## Upgrade

```bash
helm upgrade orchestra . -n orchestra --set image.tag=0.2.0
```

## Uninstall

### Helm Release
```bash
helm uninstall orchestra -n orchestra
# PVC is retained by default; delete manually if desired:
kubectl delete pvc -n orchestra -l app.kubernetes.io/name=orchestra
```

### Local Host Installation
```bash
./setup.sh --uninstall
# Or directly with optional cleanup flags:
./scripts/uninstall_orchestra.sh --purge --remove-images --yes
```
> `--purge` removes Orchestra-owned data and `/sys/fs/bpf/orchestra/mesh` pins only — it never touches `/sys/fs/bpf/cilium` or `/sys/fs/bpf/calico`.

## Orchestra Mesh (Multi-Cluster, Multi-CNI)

All Orchestra Mesh deployment instructions, `MeshVIP` CRD docs, `community_mesh` federation, per-CNI Helm examples, and mesh `--set` flags have moved to [Cross-Cluster Mesh](cross-cluster-mesh.md).

## CI Values

For testing without persistence (with eBPF and multi-cluster mesh enabled):

```bash
helm lint . -f ci/test-values.yaml
helm template orchestra . -f ci/test-values.yaml | kubectl apply --dry-run=client -f -
```

## Helm Test

```bash
helm test orchestra -n orchestra
```

Runs a connectivity test pod that verifies the gRPC port is reachable.

## Common `--set` Flags

For mesh-specific `--set` flags (`mesh.*`, `community_mesh.*`), see [Cross-Cluster Mesh](cross-cluster-mesh.md#common-helm---set-flags).

| `--set` Flag | Default | Description |
|---|---|---|
| `image.tag` | `"latest"` (`"1.1"` in `mesh-values.yaml`) | `orchestra-daemon` image tag |
| `docker.mode` | `"none"` | Docker connection mode (`none`, `socket`, or `tcp`) |
| `docker.tcpHost` | `""` | Remote Docker host (when `docker.mode=tcp`) |
| `containerd.enabled` | `true` | Mount host `containerd` socket as a `Socket` volume |
| `containerd.socketPath` | `"/run/containerd/containerd.sock"` | Host path and mount path for `containerd.sock` |
| `ebpf.enabled` | `true` | Mount `/sys/fs/bpf` and `/lib/modules` |
| `persistence.enabled` | `true` (`false` in `mesh-values.yaml`) | Enable SQLite PVC |
| `metrics.enabled` | `true` | Expose metrics port (`9090`) |
| `observability.enabled` | `true` | Enable observability subsystem config |
| `metrics.serviceMonitor.enabled` | `true` (`false` in `mesh-values.yaml`) | Create Prometheus Operator `ServiceMonitor` |