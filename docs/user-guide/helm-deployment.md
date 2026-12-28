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
  https://github.com/msaeedb40/orchestra/releases/download/<tag>/orchestra-1.2.1.tgz \
  -n orchestra-system --create-namespace \
  -f https://github.com/msaeedb40/orchestra/releases/download/<tag>/mesh-values.yaml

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
# Wait for pod
kubectl -n orchestra rollout status deployment/orchestra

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

Helm deploys the Orchestra Mesh infrastructure (`Mesh` CRD `crds/mesh.yaml`, RBAC, `ConfigMap`, and the least-privilege `orchestra-mesh-agent` `DaemonSet` built from `deployments/docker/Dockerfile.mesh`), while the `Mesh` CRD manifest describes the cluster topology and service exports/imports. The agent reconciles `Mesh` CRs live from the Kubernetes API and patches `meshes/status`.

```bash
# 1. Build daemon and mesh images (Dockerfile.daemon / Dockerfile.mesh)
./scripts/build_orchestra_daemon.sh --image
./scripts/build_mesh.sh --image
# or:
./setup.sh --daemon-image --mesh-image

# 2. Load orchestra-daemon:1.1 and orchestra-mesh:1.1 into node containers
./scripts/load-images.sh --cluster mycluster0

# 3. Deploy/upgrade orchestrad and the least-privilege mesh-agent DaemonSet
#    mesh.agent.clusterName accepts any name; mesh.agent.cni must be "cilium" or "calico".
helm upgrade --install orchestra ./deployments/kubernetes/orchestra \
  -n orchestra-system --create-namespace \
  -f ./deployments/kubernetes/mesh-values.yaml \
  --set mesh.agent.clusterName=mycluster0 \
  --set mesh.agent.cni=cilium

# 4. Apply your Mesh and MeshVIP CRD manifests (canonical mesh.orchestra.io/v1alpha1)
kubectl apply -f ./mymesh.yaml
kubectl apply -f ./mymeshvip.yaml

# 5. Inspect live Mesh / MeshVIP status, schema docs, and CLI controls
kubectl get mesh orchestra-mesh -n orchestra-system -o yaml
kubectl get meshvip orchestra-mesh-vip -n orchestra-system -o yaml
kubectl explain mesh.spec
kubectl explain meshvip.spec
orchestra mesh status
orchestra mesh routes list
orchestra mesh connectivity status
orchestra mesh leave cluster-b   # hidden aliases: deJoin, dejoin
```

### Cross-Cluster VIP Address Pool (`MeshVIP` CRD)

The chart ships `crds/meshvip.yaml` (`meshvips.mesh.orchestra.io/v1alpha1`, short name `mvip`) to pool IPv4 VIP addresses (CIDR blocks or `start-end` ranges) for services in `orchestra-system` shared between clusters, with BGP and WireGuard enabled by default:

```yaml
apiVersion: mesh.orchestra.io/v1alpha1
kind: MeshVIP
metadata:
  name: orchestra-mesh-vip
  namespace: orchestra-system
spec:
  enabled: true
  autoAssign: true
  serviceNamespace: orchestra-system
  addresses:
    - 172.24.0.200-172.24.0.250
    - 10.200.0.0/24
  clusters:
    - mycluster0
    - mycluster1
  services:
    - name: mycluster0-api
      namespace: orchestra-system
      cluster: mycluster0
      preferredIP: 172.24.0.200
  advertisement:
    bgp:
      enabled: true
      localASN: 64512
      peerASN: 64513
      port: 179
    wireguard:
      enabled: true
      tunnelInterface: orch-net0
      port: 51820
```

### Optional Community Mesh (`community_mesh`)

`community_mesh` provides optional provider-mesh federation for existing Cilium Cluster Mesh or Calico/Tigera multi-cluster domains. It is **disabled by default** and never required by core Orchestra Mesh. Enabling it renders the `orchestra-community-mesh` ConfigMap:

```bash
helm upgrade --install orchestra ./deployments/kubernetes/orchestra \
  -n orchestra-system \
  -f ./deployments/kubernetes/mesh-values.yaml \
  --set mesh.agent.clusterName=mycluster0 \
  --set mesh.agent.cni=cilium \
  --set community_mesh.enabled=true
```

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

# Cilium cluster
helm upgrade --install orchestra ./orchestra/deployments/kubernetes/orchestra \
  -n orchestra-system --create-namespace \
  -f ./orchestra/deployments/kubernetes/mesh-values.yaml \
  --set mesh.agent.clusterName=mycluster0 \
  --set mesh.agent.cni=cilium

# Calico cluster
helm upgrade --install orchestra ./orchestra/deployments/kubernetes/orchestra \
  -n orchestra-system --create-namespace \
  -f ./orchestra/deployments/kubernetes/mesh-values.yaml \
  --set mesh.agent.clusterName=mycluster6 \
  --set mesh.agent.cni=calico


# helm orchestra

Common `--set` flags for `helm upgrade --install orchestra`:

```bash
helm upgrade --install orchestra ./deployments/kubernetes/orchestra \
  -n orchestra-system --create-namespace \
  -f ./deployments/kubernetes/mesh-values.yaml \
  --set image.tag=1.1 \
  --set mesh.spec.enabled=true \
  --set mesh.spec.transport.wireguardPort=51820 \
  --set mesh.spec.transport.tunnelInterface=orch-net0 \
  --set mesh.spec.security.trustDomain=mesh.local \
  --set mesh.agent.enabled=true \
  --set mesh.agent.clusterName=mycluster0 \
  --set mesh.agent.cni=cilium \
  --set ebpf.enabled=true \
  --set community_mesh.enabled=false \
  --set persistence.enabled=false \
  --set metrics.serviceMonitor.enabled=false
```

| `--set` Flag | Default | Description |
|---|---|---|
| `image.tag` | `"latest"` (`"1.1"` in `mesh-values.yaml`) | `orchestra-daemon` image tag |
| `docker.mode` | `"socket"` | Docker connection mode (`socket` or `tcp`) |
| `docker.tcpHost` | `""` | Remote Docker host (when `docker.mode=tcp`) |
| `containerd.enabled` | `true` | Mount host `containerd` socket as a `Socket` volume |
| `containerd.socketPath` | `"/run/containerd/containerd.sock"` | Host path and mount path for `containerd.sock` |
| `ebpf.enabled` | `true` | Mount `/sys/fs/bpf` and `/lib/modules` |
| `mesh.spec.enabled` | `true` | Enable Orchestra Mesh |
| `mesh.spec.transport.enabled` | `true` | Enable WireGuard tunnel transport |
| `mesh.spec.transport.wireguardPort` | `51820` | WireGuard UDP listen port |
| `mesh.spec.transport.tunnelInterface` | `"orch-net0"` | Orchestra-owned WireGuard interface |
| `mesh.spec.routing.bgp.enabled` | `true` | Enable native Orchestra BGP peering and route exchange |
| `mesh.spec.routing.bgp.localASN` | `64512` | Local BGP AS number (synced from Mesh CR `spec.routing.bgp.localASN` when `ORCHESTRA_MESH_BGP_LOCAL_ASN` is unset) |
| `mesh.spec.routing.bgp.peerASN` | `64513` | Remote peer BGP AS number |
| `mesh.spec.routing.bgp.port` | `179` | BGP TCP port |
| `mesh.vip.enabled` | `true` | Enable `MeshVIP` cross-cluster VIP pooling |
| `mesh.vip.namespace` | `"orchestra-system"` | Default namespace for `MeshVIP` services |
| `mesh.spec.security.trustDomain` | `"mesh.local"` | Mesh trust and DNS domain |
| `mesh.agent.enabled` | `true` | Deploy `orchestra-mesh-agent` DaemonSet |
| `mesh.agent.clusterName` | `""` | Local cluster name (any name) |
| `mesh.agent.cni` | `""` | Local CNI provider (`cilium` or `calico`) |
| `community_mesh.enabled` | `false` | Enable optional provider-mesh federation |
| `community_mesh.vrfTable` | `300` | Dedicated VRF/routing table for federation |
| `persistence.enabled` | `true` (`false` in `mesh-values.yaml`) | Enable SQLite PVC |
| `metrics.enabled` | `true` | Expose metrics port (`9090`) |
| `observability.enabled` | `true` | Enable observability subsystem config |
| `metrics.serviceMonitor.enabled` | `true` (`false` in `mesh-values.yaml`) | Create Prometheus Operator `ServiceMonitor` |