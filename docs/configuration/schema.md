# Configuration Schema Reference

Orchestra clusters can be declaratively configured using Kubernetes-style YAML or TOML manifests.

## Example YAML Manifest

```yaml
apiVersion: orchestra.io/v1alpha1
kind: Cluster
metadata:
  name: production-cluster
  labels:
    environment: production
    owner: devops-team
spec:
  kubernetes_version: v1.37.1
  nodes:
    control_plane:
      count: 3
      image: orchestra-node:1.37.1
      port_mappings:
        - host_port: 6443
          container_port: 6443
          protocol: TCP
    workers:
      count: 5
      image: orchestra-node:1.37.1
  network:
    mode: bridge
    bridge_name: orch-br0
    cni: cilium
    service_proxy: none
    pod_cidr: 10.244.0.0/16
    service_cidr: 10.96.0.0/12
  ebpf:
    enabled: true
    bpf_fs_path: /sys/fs/bpf
    packet_sampling_rate: 100
  observability:
    enabled: true
    log_level: info
  security:
    enabled: true
```

## Equivalent TOML Manifest

```toml
[metadata]
name = "production-cluster"

[spec]
kubernetes_version = "v1.37.1"

[spec.nodes.control_plane]
count = 3
image = "orchestra-node:1.37.1"

[spec.nodes.workers]
count = 5
image = "orchestra-node:1.37.1"

[spec.network]
mode = "bridge"
cni = "cilium"
pod_cidr = "10.244.0.0/16"
service_cidr = "10.96.0.0/12"

[spec.proxy]
mode = "none"

[spec.ebpf]
enabled = true
```

---

## Field Reference

> **Note:** The `--cni` and `--proxy-mode` CLI flags map to `spec.network.cni` and `spec.proxy.mode` respectively. These are parsed by the daemon's gRPC server via `FromStr` implementations on the `CniPlugin` and `ServiceProxyMode` enums in `orchestra-core::network`.

### `metadata`

| Field | Type | Required | Description |
|-------|------|----------|-------------|
| `name` | String | ✅ | RFC 1123 DNS-compliant cluster name |
| `labels` | Map | — | Key-value pairs for organizational indexing |

### `spec`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `kubernetesVersion` | String | latest stable | Kubernetes version (`v1.35.x` – `v1.37.x`) |

### `spec.nodes.controlPlane`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `count` | Integer | `1` | Number of control-plane nodes. Use `3` for HA (etcd quorum) |
| `image` | String | `orchestra-node:1.37.1` | OCI image for control-plane containers |
| `portMappings` | List | — | Host→container port forwards (e.g. API server on 6443) |

### `spec.nodes.workers`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `count` | Integer | `2` | Number of worker nodes |
| `image` | String | `orchestra-node:1.37.1` | OCI image for worker containers |

### `spec.network`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `mode` | String | `bridge` | Network topology: `bridge`, `host`, `overlay` |
| `cni` | String | `cilium` | CNI plugin: `cilium`, `calico` |
| `podCidr` | String | `10.244.0.0/16` | IPv4 CIDR for Pod IP allocation |
| `serviceCidr` | String | `10.96.0.0/12` | IPv4 CIDR for Service VIPs |
| `bridgeName` | String | auto | Linux bridge interface name |

> **Subnet selection:** The Docker node network subnet (`172.x.x.x`) is selected automatically by scanning for available `/16` blocks in `172.16–172.31`. This does not conflict with `podCidr` or `serviceCidr`.

### `spec.proxy`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `mode` | String | `none` | Service load-balancer: `none`, `cni`, `orchestra` (eBPF) |

> **Cilium restriction:** `proxy.mode = orchestra` is incompatible with `cni = cilium`. Orchestra's validator rejects this combination.

### `spec.ebpf`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | Boolean | `true` | Attach Orchestra's in-kernel XDP/TC hooks |
| `bpfFsPath` | String | `/sys/fs/bpf` | BPF filesystem mount point |
| `packetSamplingRate` | Integer | `100` | Percentage of packets sampled for observability (0–100) |
| `serviceLb` | Boolean | `true` | Enable eBPF service load balancer |
| `conntrack` | Boolean | `true` | Enable BPF connection tracking |

### `spec.observability`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | Boolean | `false` | Enable Prometheus metrics and OpenTelemetry tracing |
| `log_level` | String | `info` | Log filter (e.g. `info`, `debug`, `info,orchestra_daemon=debug`) |

### `spec.security`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | Boolean | `true` | Enable capability checks, seccomp profiles, and audit logging |

### `spec.mesh`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | Boolean | `false` | Enable `orchestra-mesh` multi-cluster networking (requires `ebpf.enabled = true`) |
| `trust_domain` | String | `mesh.local` | Global mesh trust and DNS domain (`<service>.<namespace>.<trust_domain>`) |
| `wireguard_port` | Integer | `51820` | UDP port for inter-cluster WireGuard tunnels |
| `tunnel_interface` | String | `orch-wg0` | WireGuard tunnel interface name |
| `exports` | List | `[]` | Services exported to the mesh (`service_name`, `namespace`, `source_cluster`, `fqdn`) |
| `imports` | List | `[]` | Services imported from peer clusters (`service_name`, `namespace`, `source_cluster`, `fqdn`) |

---

## Validation Rules

The daemon validates all manifests before provisioning. Key rules:

1. **`cni`** only allows `cilium` or `calico` (`kube-proxy` is always skipped via `--skip-phases=addon/kube-proxy`).
2. **`proxy.mode = orchestra`** is blocked when `cni = cilium` (use `none` or `cni` with `kubeProxyReplacement=true`).
3. **`controlPlane.count`** must be `1` or `3` (single or HA quorum).
4. **`kubernetesVersion`** must match a supported node image: `v1.35.x`, `v1.36.x`, or `v1.37.x`.
5. **`name`** must be a valid RFC 1123 DNS label (lowercase, alphanumeric, hyphens).

---

## Pre-configured Profiles

Use `--profile` with `cluster create` for quick starts:

| Profile | Control Plane | Workers | CNI | Proxy |
|---------|:---:|:---:|-----|-------|
| `dev` | 1 | 1 | `cilium` | `none` |
| `standard` | 1 | 3 | `cilium` | `cni` |
| `ha` | 3 | 5 | `calico` | `orchestra` |

```bash
orchestra cluster create my-cluster --profile dev
orchestra cluster create prod-cluster --profile standard
orchestra cluster create ha-cluster --profile ha
```

---

## Multi-Cluster Mesh Deployment (Multi-CNI)

To enable `orchestra-mesh` across separate Calico and Cilium clusters with non-overlapping `pod_cidr`s:

```bash
# 1. Deploy/upgrade orchestrad with mesh enabled
helm upgrade --install orchestra ./orchestra/deployments/kubernetes/orchestra \
  -f ./orchestra/deployments/kubernetes/mesh-values.yaml

# 2. Deploy the per-cluster mesh agents to each cluster's kubeconfig context
kubectl --context <mycluster1-ctx> apply -f ./orchestra/deployments/kubernetes/orchestra-mesh-agent-calico.yaml
kubectl --context <mycluster2-ctx> apply -f ./orchestra/deployments/kubernetes/orchestra-mesh-agent-cilium.yaml

# 3. Enable, initialize, and join both clusters
orchestra mesh enable
orchestra mesh init
orchestra mesh join mycluster1
orchestra mesh join mycluster2
orchestra mesh status
```

### Helm `mesh.clusters` Schema (`values.yaml` / `ci/test-values.yaml`)

The Helm chart (`orchestra/deployments/kubernetes/orchestra/values.yaml` and `ci/test-values.yaml`) tracks multi-cluster source/destination topology under `mesh.clusters`:

| Field | Type | Description |
|-------|------|-------------|
| `src_cluster` / `dst_cluster` | String | Source / destination cluster name |
| `src_cni` / `dst_cni` | String | Source / destination CNI (`calico` or `cilium`) |
| `src_cluster_ip` / `dst_cluster_ip` | String | Cluster Pod/gateway IP |
| `src_service_cidr` / `dst_service_cidr` | String | Cluster Service CIDR |
| `src_import` / `dst_import` | List | Imported mesh service FQDNs |
| `src_export` / `dst_export` | List | Exported mesh service FQDNs |

Validate Helm chart rendering with CI test values (see also `configs/examples/mesh.yaml` and `configs/examples/mesh-values.yaml`):

```bash
helm lint ./orchestra/deployments/kubernetes/orchestra \
  -f ./orchestra/deployments/kubernetes/orchestra/ci/test-values.yaml
helm template orchestra ./orchestra/deployments/kubernetes/orchestra \
  -f ./orchestra/deployments/kubernetes/orchestra/ci/test-values.yaml
```

### Per-Cluster Mesh Agent Schema (`orchestra-mesh-agent-calico.yaml` / `orchestra-mesh-agent-cilium.yaml`)

Each participating cluster runs an `orchestra-mesh-agent` `DaemonSet` in `orchestra-system` configured via `ConfigMap` (`orchestra-mesh-config`):


| Resource / Field | Value / Type | Description |
|---|---|---|
| `metadata.namespace` | `orchestra-system` | Target namespace for the mesh agent |
| `ConfigMap.data.ORCHESTRA_CLUSTER_NAME` | String | Cluster name (`mycluster1` for Calico, `mycluster2` for Cilium) |
| `ConfigMap.data.ORCHESTRA_CNI` | String | Local CNI plugin (`calico` or `cilium`) |
| `ConfigMap.data.ORCHESTRA_MESH_IFACE` | String | WireGuard tunnel interface (`orch-wg0`) |
| `DaemonSet.spec.template.spec.hostNetwork` | `true` | Shares host network namespace for WireGuard & eBPF hooks |
| `DaemonSet.spec.template.spec.dnsPolicy` | `ClusterFirstWithHostNet` | Preserves cluster DNS resolution with `hostNetwork: true` |
| `containers[0].image` | `orchestra-mesh:1.1` | Orchestra Mesh agent container image |
| `containers[0].ports[0]` | `51820/UDP` (`hostPort: 51820`) | WireGuard inter-cluster tunnel endpoint |
| `containers[0].securityContext.privileged` | `true` | Required for eBPF/TC attachment and tunnel management |
| `containers[0].securityContext.capabilities.add` | `NET_ADMIN`, `SYS_ADMIN`, `SYS_RESOURCE`, `IPC_LOCK` | Kernel networking and BPF map/program capabilities |
| `volumeMounts` (`bpf-fs`, `kernel-modules`) | `/sys/fs/bpf`, `/lib/modules` (read-only) | Host BPF filesystem and kernel modules |

```yaml
apiVersion: v1
kind: Namespace
metadata:
  name: orchestra-system
---
apiVersion: v1
kind: ConfigMap
metadata:
  name: orchestra-mesh-config
  namespace: orchestra-system
data:
  ORCHESTRA_CLUSTER_NAME: "" 
  ORCHESTRA_CNI: ""            
  ORCHESTRA_MESH_IFACE: "orch-wg0"
---
apiVersion: apps/v1
kind: DaemonSet
metadata:
  name: orchestra-mesh-agent
  namespace: orchestra-system
  labels:
    app.kubernetes.io/name: orchestra-mesh-agent
    orchestra.io/cni: calico           # or cilium
spec:
  selector:
    matchLabels:
      app.kubernetes.io/name: orchestra-mesh-agent
  template:
    metadata:
      labels:
        app.kubernetes.io/name: orchestra-mesh-agent
        orchestra.io/cni: calico       # or cilium
    spec:
      hostNetwork: true
      dnsPolicy: ClusterFirstWithHostNet
      containers:
        - name: orchestra-mesh
          image: orchestra-mesh:1.1
          imagePullPolicy: IfNotPresent
          envFrom:
            - configMapRef:
                name: orchestra-mesh-config
          ports:
            - name: wireguard
              containerPort: 51820
              hostPort: 51820
              protocol: UDP
          securityContext:
            privileged: true
            capabilities:
              add:
                - NET_ADMIN
                - SYS_ADMIN
                - SYS_RESOURCE
                - IPC_LOCK
          volumeMounts:
            - name: bpf-fs
              mountPath: /sys/fs/bpf
            - name: kernel-modules
              mountPath: /lib/modules
              readOnly: true
      volumes:
        - name: bpf-fs
          hostPath:
            path: /sys/fs/bpf
            type: DirectoryOrCreate
        - name: kernel-modules
          hostPath:
            path: /lib/modules
            type: Directory
```