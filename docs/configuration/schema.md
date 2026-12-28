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
| `tunnel_interface` | String | `orch-net0` | WireGuard tunnel interface name |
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

Helm deploys Orchestra Mesh infrastructure (`crds/mesh.yaml`, RBAC, `ConfigMap`, and the least-privilege `orchestra-mesh-agent` `DaemonSet` using `deployments/docker/Dockerfile.mesh`), while the `Mesh` CRD (`mesh.orchestra.io/v1alpha1`) describes the participating clusters, CIDRs, and service exports/imports:

```bash
# 1. Build orchestra-mesh:1.1 from deployments/docker/Dockerfile.mesh
./scripts/build_mesh.sh --image

# 2. Deploy/upgrade orchestrad and the least-privilege mesh-agent DaemonSet
helm upgrade --install orchestra ./deployments/kubernetes/orchestra \
  -f ./deployments/kubernetes/mesh-values.yaml

# 3. Apply the Mesh CRD manifest
kubectl apply -f ./mymesh.yaml

# 4. Enable, initialize, and join clusters
orchestra mesh enable
orchestra mesh init
orchestra mesh join cluster-a
orchestra mesh join cluster-b
orchestra mesh status
```

### Canonical `Mesh` CRD & Helm Values Schema (`mesh.orchestra.io/v1alpha1`)

| Field | Type | Description |
|-------|------|-------------|
| `spec.enabled` | Boolean | Enable Orchestra Mesh |
| `spec.transport.type` | String | Tunnel transport (`WireGuard`) |
| `spec.transport.wireguardPort` | Integer | UDP port for WireGuard tunnels (default `51820`) |
| `spec.transport.tunnelInterface` | String | Orchestra-owned interface name (must start with `orch-`, default `orch-net0`) |
| `spec.routing.bgp.enabled` | Boolean | Enable native BGP peering and route exchange |
| `spec.routing.bgp.localASN` | Integer | Local BGP AS number (synced to `orchestra-mesh-agent` when `ORCHESTRA_MESH_BGP_LOCAL_ASN` is unset) |
| `spec.routing.bgp.peerASN` | Integer | Remote peer BGP AS number |
| `spec.routing.bgp.port` | Integer | BGP TCP listen port (default `179`) |
| `clusters[].endpoint.publicKey` | String | Optional WireGuard peer public key (falls back to `ORCHESTRA_PEER_<NAME>_PUBKEY`) |
| `clusters[].endpoint.persistentKeepalive` | Integer | Optional WireGuard keepalive interval in seconds (default `25`) |
| `spec.security.trustDomain` | String | Mesh trust and DNS domain (default `mesh.local`) |
| `spec.security.mutualTLS` | Boolean | Enable mutual authentication for peer clusters |
| `spec.security.encryption` | Boolean | Enable encrypted WireGuard transport |
| `clusters[].name` | String | Participating cluster name |
| `clusters[].cni` | String | Local CNI provider (`cilium` or `calico`) |
| `clusters[].endpoint.address` | String | Reachable peer gateway/node IP address |
| `clusters[].endpoint.port` | Integer | Peer WireGuard UDP port (default `51820`) |
| `clusters[].networking.podCIDR` | List | Non-overlapping Pod CIDRs for the cluster |
| `clusters[].networking.serviceCIDR` | String | Non-overlapping Service CIDR (e.g. `10.96.0.0/12`, `10.112.0.0/12`, `10.128.0.0/12`, `10.144.0.0/12`) |
| `clusters[].services.import` | List | Imported services (`namespace`, `name`) |
| `clusters[].services.export` | List | Exported services (`namespace`, `name`) |

> **CIDR validation:** `ClusterRegistry` rejects joining any cluster whose `podCIDR` **or** `serviceCIDR` overlaps an existing cluster. When using `/12` Service CIDRs, step the second octet by `16` (`10.96.0.0/12`, `10.112.0.0/12`, `10.128.0.0/12`, `10.144.0.0/12`).

Validate Helm chart rendering with CI test values:

```bash
helm lint ./deployments/kubernetes/orchestra \
  -f ./deployments/kubernetes/orchestra/ci/test-values.yaml
helm template orchestra ./deployments/kubernetes/orchestra \
  -f ./deployments/kubernetes/orchestra/ci/test-values.yaml
```

### Least-Privilege Mesh Agent Runtime (`templates/mesh-agent-daemonset.yaml`)

Each participating cluster runs an `orchestra-mesh-agent` `DaemonSet` managed by Helm:

| Resource / Field | Value / Type | Description |
|---|---|---|
| `ConfigMap.data.ORCHESTRA_CLUSTER_NAME` | String | Local cluster name (any name) |
| `ConfigMap.data.ORCHESTRA_CNI` | String | Local CNI plugin (`cilium` or `calico`; validated at Helm render time) |
| `ConfigMap.data.ORCHESTRA_MESH_IFACE` | String | WireGuard tunnel interface (default `orch-net0`) |
| `ConfigMap.data.ORCHESTRA_MESH_WIREGUARD_PORT` | Integer | WireGuard UDP listen port (`51820`) |
| `ConfigMap.data.ORCHESTRA_MESH_TRUST_DOMAIN` | String | Trust/DNS domain (`mesh.local`) |
| `ConfigMap.data.ORCHESTRA_COMMUNITY_MESH_ENABLED` | Boolean string | Optional federation toggle (`"false"` by default) |
| `env.ORCHESTRA_METRICS_ADDR` | String | Prometheus `/metrics` and `/healthz` bind address (default `0.0.0.0:9090`) |
| `DaemonSet.spec.template.spec.hostNetwork` | `true` | Shares host network namespace for WireGuard & eBPF hooks |
| `DaemonSet.spec.template.spec.dnsPolicy` | `ClusterFirstWithHostNet` | Preserves cluster DNS resolution with `hostNetwork: true` |
| `containers[0].image` | `orchestra-mesh:1.1` | Built from `deployments/docker/Dockerfile.mesh` (`--target mesh-runtime`) |
| `containers[0].ports[0]` | `51820/UDP` (`hostPort: 51820`) | WireGuard inter-cluster tunnel endpoint |
| `containers[0].securityContext.privileged` | `false` | Least-privilege runtime (no broad privileged mode) |
| `containers[0].securityContext.allowPrivilegeEscalation` | `false` | Disables privilege escalation |
| `containers[0].securityContext.capabilities.drop` | `["ALL"]` | Drops all default Linux capabilities |
| `containers[0].securityContext.capabilities.add` | `["NET_ADMIN", "BPF", "PERFMON", "IPC_LOCK"]` | Minimum capabilities for Netlink, WireGuard, and isolated eBPF |
| `volumeMounts` (`bpf-fs`) | `/sys/fs/bpf` | Host BPF filesystem (Orchestra pins strictly under `/sys/fs/bpf/orchestra/mesh/`) |

### Optional Community Mesh (`community_mesh` in `values.yaml`)

When `community_mesh.enabled: true`, Helm renders `templates/community-mesh-configmap.yaml` (`orchestra-community-mesh`). It is disabled by default and never required by core Orchestra Mesh.

| Field | Type | Default | Description |
|---|---|---|---|
| `community_mesh.enabled` | Boolean | `false` | Enable optional provider-mesh federation |
| `community_mesh.vrfTable` | Integer | `300` | Dedicated VRF/routing table for cross-domain routes |
| `community_mesh.domains` | Array | `[]` | External Cilium Cluster Mesh / Calico/Tigera domains |
| `community_mesh.gateway` | Object | `{enabled: false}` | Federation gateway endpoint & optional WireGuard port (`51821`) |
| `community_mesh.routeAuthorization` | Array | `[]` | Explicit inter-domain prefix allowlists (default-deny) |