# Cross-Cluster Mesh (Orchestra Mesh)

Orchestra Mesh connects multiple Kubernetes clusters into one coordinated multi-cluster network **independently of Cilium Cluster Mesh and Calico's native mesh**. It supports heterogeneous Cilium and Calico clusters with WireGuard encryption, isolated FRRouting (`frr`) BGP peering, isolated Linux routing table `200`, global dual-stack service discovery (`<service>.<namespace>.mesh.local`, `A`/`AAAA`), cross-cluster VIP pooling (`MeshVIP`), and default-deny policies.

---

## Architecture & Isolation Guarantees

- **Provider-neutral adapters (`provider_adapters/`)**: Read-only `CiliumAdapter` and `CalicoAdapter` implement the shared `CniProviderAdapter` trait; Orchestra never modifies Cilium- or Calico-owned eBPF programs, maps, or policy engines. Includes fail-safe multi-CNI detection (`resolve_detection()`, `ambiguous`, `has_conflict()`), read-only encapsulation inference (`infer_cilium_encapsulation_mode`, `infer_calico_encapsulation_mode`), and `validate_cluster_pod_cidr_matrix()` returning typed `MeshError::PodCidrOverlap`.
- **WireGuard tunnels (`orch-*`)**: Managed independently (default interface `orch-net0`, UDP `51820`) with X25519 key generation, zero-downtime key rotation, dynamic endpoint updates (`TunnelManager::update_peer_endpoint()`), automatic peer public key discovery (`GET /wireguard/pubkey` on `:9090`), and handshake/counter telemetry feeding health and connectivity state.
- **Isolated FRRouting BGP (`routing/frr`)**: Engine-agnostic `BgpEngine` trait backed solely by isolated FRRouting (`BgpEngineKind::Frr`, strictly scoped under `/run/orchestra/mesh/frr`; custom `bgpd` retired). Authenticated peering over dedicated TCP port `1790` (rejects port `179` to prevent Calico BGP collisions), distinct per-peer ASN allocation (`allocate_peer_asn()`), typed `MeshError::UnauthorizedPrefix` rejection, CIDR overlap rejection (Pod and Service CIDRs), dual-stack IPv6 `rtnetlink` route framing (`build_ipv6_route_msg()`), token-accurate `detect_rule_priority_conflict()`, and route programming strictly inside dedicated Linux routing table `200`.
- **Pinned CNI Compatibility Matrix**: Explicitly validated minor ranges enforced in `provider_adapters/compatibility.rs` — **Cilium `1.14–1.17`** and **Calico `3.26–3.29`**, plus `require_wireguard_and_netlink()` returning typed `MeshError::MissingKernelCapability`.
- **Isolated eBPF & Safe Fallback**: BPF objects are pinned exclusively under `/sys/fs/bpf/orchestra/mesh/{programs,maps,links,pins}`, firewall rules live under `inet orchestra_mesh`, and `attach_mesh_hook()` returns typed `MeshError::EbpfHookConflict` while `try_attach_mesh_hook()` falls back cleanly to `DataplaneAttachMode::BaselineFallback` (WireGuard + Netlink) if provider hooks occupy an interface.
- **WireGuard Transport & Anti-Recursion**: Dual-stack `compute_tunnel_mtu()` (`1440` IPv4 / `1420` IPv6 on `1500` underlay; `1432` PPPoE), `compute_tunnel_mtu_with_encap()` (`vxlan`, `geneve`, `ipip`, `native`), and `validate_no_endpoint_recursion()` prevent underlay endpoint loops inside `AllowedIPs`.
- **Identity, Trust & Policy**: Cluster + `NodeIdentity` (with cluster cascade revocation), `PeerRole` / `PeerAuthBinding` (`bind_peer()`, `verify_peer_binding()`) binding WireGuard keys and BGP neighbor IPs, CRL fingerprint tracking and `TrustAuditEvent` logs, `PolicyDecision` audit metadata, and `authorize_exported_and_imported()` requiring both explicit export and import under default-deny.
- **Global Services & Dual-Stack DNS**: Services are exposed as `<service>.<namespace>.mesh.local` with both `A` (IPv4) and `AAAA` (IPv6) resolution, `expire_unhealthy_endpoints()` automatic eviction, local-cluster preference, deterministic weighted load balancing, health-aware failover, and `is_mesh_local_domain()` preventing hijacking of `cluster.local`.
- **Observability & Readiness**: Exposes Prometheus metrics at `:9090/metrics` (including `orchestra_mesh_policy_denies_total` and `orchestra_mesh_dns_queries_total`), `ReadinessSummary` at `:9090/healthz`, BGP status at `:9090/bgp`, WireGuard public key at `:9090/wireguard/pubkey`, and structured audit logs (`orchestra_mesh::audit`).
- **Container Image**: Built via `deployments/docker/Dockerfile.mesh` (`--target mesh-runtime`) and `./scripts/build_mesh.sh --image` (`INSTALL_FRR=true` by default; pass `--without-frr` to omit FRRouting).
- **Location-Independent Cluster Metadata**: `ClusterRegistry::set_location()` / `location()` tracks region/zone/cloud/datacenter labels with automatic cleanup on `deregister()`.
- **Topology & Disconnect Policy**: Supports `gateway` (default) and `distributed` topologies, plus `retain-last-known-good` (default, 300s) and `withdraw-on-timeout` controller disconnect policies with `ReconcileBackoff` and monotonic `desired_state_version`.
- **`containerd` Socket Mount & Lazy Docker Fallback**: Helm mounts `/run/containerd/containerd.sock` (`containerd.enabled: true`) into both `orchestrad` and `orchestra-mesh-agent` and exposes `CONTAINERD_SOCKET`. Set `--set docker.mode=none` for in-cluster `containerd`-only nodes (`orchestrad` starts in mesh-only mode via `DockerClient::connect_lazy()`).

---

## Deployment with Helm

Helm deploys the Orchestra Mesh infrastructure (`Mesh` CRD `crds/mesh.yaml`, `MeshVIP` CRD `crds/meshvip.yaml`, RBAC, `ConfigMap`, and the least-privilege `orchestra-mesh-agent` `DaemonSet` built from `deployments/docker/Dockerfile.mesh`). The agent reconciles `Mesh` and `MeshVIP` CRs live from the Kubernetes API and patches `meshes/status` and `meshvips/status`.

### Quick Start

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

### Per-CNI Cluster Examples

```bash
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
```

### Common Helm `--set` Flags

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
| `mesh.spec.enabled` | `true` | Enable Orchestra Mesh |
| `mesh.spec.transport.enabled` | `true` | Enable WireGuard tunnel transport |
| `mesh.spec.transport.wireguardPort` | `51820` | WireGuard UDP listen port |
| `mesh.spec.transport.tunnelInterface` | `"orch-net0"` | Orchestra-owned WireGuard interface |
| `mesh.spec.routing.topology` | `"gateway"` | Peer placement topology (`"gateway"` or `"distributed"`) |
| `mesh.spec.routing.bgp.enabled` | `true` | Enable Orchestra BGP peering and route exchange |
| `mesh.spec.routing.bgp.engine` | `"frr"` | BGP engine (isolated FRRouting `"frr"`) |
| `mesh.spec.routing.bgp.localASN` | `64512` | Local BGP AS number (synced from Mesh CR `spec.routing.bgp.localASN` when `ORCHESTRA_MESH_BGP_LOCAL_ASN` is unset) |
| `mesh.spec.routing.bgp.peerASN` | `64513` | Remote peer BGP AS number (auto-allocated distinctly per joined cluster) |
| `mesh.spec.routing.bgp.port` | `1790` | Dedicated BGP TCP port (avoids Calico's default port `179`) |
| `mesh.spec.disconnectPolicy` | `"retain-last-known-good"` | Controller disconnect behavior (`"retain-last-known-good"` or `"withdraw-on-timeout"`) |
| `mesh.vip.enabled` | `true` | Enable `MeshVIP` cross-cluster VIP pooling |
| `mesh.vip.namespace` | `"orchestra-system"` | Default namespace for `MeshVIP` services |
| `mesh.spec.security.trustDomain` | `"mesh.local"` | Mesh trust and DNS domain |
| `mesh.agent.enabled` | `true` | Deploy `orchestra-mesh-agent` DaemonSet |
| `mesh.agent.clusterName` | `""` | Local cluster name (any name) |
| `mesh.agent.cni` | `""` | Local CNI provider (`cilium` or `calico`) |
| `community_mesh.enabled` | `false` | Enable optional provider-mesh federation |
| `community_mesh.vrfTable` | `300` | Dedicated VRF/routing table for federation |

### Validate Helm Chart Rendering

```bash
helm lint ./deployments/kubernetes/orchestra \
  -f ./deployments/kubernetes/orchestra/ci/test-values.yaml
helm template orchestra ./deployments/kubernetes/orchestra \
  -f ./deployments/kubernetes/orchestra/ci/test-values.yaml | kubectl apply --dry-run=client -f -
```

---

## WireGuard Public Key Auto-Detection

Each `orchestra-mesh-agent` exposes its generated WireGuard public key on its HTTP server:

```text
GET http://<node-ip>:9090/wireguard/pubkey
```

Returns `200 OK` (`text/plain; charset=utf-8`) with the base64 public key, or `503 Service Unavailable` if the keypair is not yet initialized.

When configuring each WireGuard peer, `orchestra-mesh-agent` resolves the peer's public key in order:

1. `spec.clusters[].endpoint.publicKey` in the `Mesh` CR (explicit override)
2. `ORCHESTRA_PEER_<NAME>_PUBKEY` environment variable (explicit override)
3. Auto-detect via `GET http://<peer_ip>:<port>/wireguard/pubkey` (2-second timeout; defaults to the metrics port `9090`, overridable via `ORCHESTRA_PEER_DISCOVERY_PORT`), caching the last known key as a fallback if a later fetch fails.

You can omit `endpoint.publicKey` in your `Mesh` manifest when agents can reach each other on `:9090`.

---

## CLI Reference (`orchestra mesh`)

Manages Orchestra Mesh multi-cluster networking across heterogeneous Cilium and Calico clusters.

| Command | Description |
|---------|-------------|
| `orchestra mesh enable` | Enable Orchestra Mesh |
| `orchestra mesh init` | Initialize the Orchestra Mesh control plane |
| `orchestra mesh join <CLUSTER>` | Join a cluster to Orchestra Mesh |
| `orchestra mesh leave <CLUSTER>` | Remove a cluster from Orchestra Mesh (hidden aliases: `deJoin`, `dejoin`) |
| `orchestra mesh disable` | Disable Orchestra Mesh and tear down tunnels/routes |
| `orchestra mesh status` | Inspect mesh status and participating clusters |
| `orchestra mesh services list` | List global services (`<service>.<namespace>.mesh.local`) |
| `orchestra mesh routes list` | List cross-cluster mesh routes |
| `orchestra mesh connectivity status` | Inspect inter-cluster tunnel connectivity |

```bash
orchestra mesh enable
orchestra mesh init
orchestra mesh join cluster-a
orchestra mesh join cluster-b
orchestra mesh status
```

---

## Cross-Cluster VIP Address Pool (`MeshVIP` CRD)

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
      port: 1790
    wireguard:
      enabled: true
      tunnelInterface: orch-net0
      port: 51820
```

---

## Schema Reference

### Cluster Manifest `spec.mesh`

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `enabled` | Boolean | `false` | Enable `orchestra-mesh` multi-cluster networking (requires `ebpf.enabled = true`) |
| `trust_domain` | String | `mesh.local` | Global mesh trust and DNS domain (`<service>.<namespace>.<trust_domain>`) |
| `wireguard_port` | Integer | `51820` | UDP port for inter-cluster WireGuard tunnels |
| `tunnel_interface` | String | `orch-net0` | WireGuard tunnel interface name |
| `exports` | List | `[]` | Services exported to the mesh (`service_name`, `namespace`, `source_cluster`, `fqdn`) |
| `imports` | List | `[]` | Services imported from peer clusters (`service_name`, `namespace`, `source_cluster`, `fqdn`) |

### Canonical `Mesh` CRD Schema (`mesh.orchestra.io/v1alpha1`)

| Field | Type | Description |
|-------|------|-------------|
| `spec.enabled` | Boolean | Enable Orchestra Mesh |
| `spec.transport.type` | String | Tunnel transport (`WireGuard`) |
| `spec.transport.wireguardPort` | Integer | UDP port for WireGuard tunnels (default `51820`) |
| `spec.transport.tunnelInterface` | String | Orchestra-owned interface name (must start with `orch-`, default `orch-net0`) |
| `spec.routing.topology` | String | Peer placement topology (`gateway` or `distributed`, default `gateway`) |
| `spec.routing.bgp.enabled` | Boolean | Enable Orchestra BGP peering and route exchange |
| `spec.routing.bgp.engine` | String | BGP engine (isolated `"frr"` only; rejected otherwise by CRD validation) |
| `spec.routing.bgp.localASN` | Integer | Local BGP AS number (synced to `orchestra-mesh-agent` when `ORCHESTRA_MESH_BGP_LOCAL_ASN` is unset) |
| `spec.routing.bgp.peerASN` | Integer | Remote peer BGP AS number |
| `spec.routing.bgp.port` | Integer | Dedicated BGP TCP listen port (default `1790`, avoids Calico port `179`) |
| `spec.disconnectPolicy` | String | Controller disconnect policy (`retain-last-known-good` or `withdraw-on-timeout`) |
| `spec.policies[]` | List | Optional cross-cluster policy rules (`name`, `sourceCluster`, `sourceNamespace`, `targetCluster`, `targetNamespace`, `targetService`, `action`: `Allow`/`Deny`) |
| `clusters[].endpoint.publicKey` | String | Optional WireGuard peer public key (falls back to `ORCHESTRA_PEER_<NAME>_PUBKEY`, then auto-detect via `GET /wireguard/pubkey`) |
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

---

## Verification & Integration Tests

Run the full `orchestra-mesh` unit and integration suite (**68 tests**):

```bash
cargo test -p orchestra-mesh
```

| Test File | Coverage |
|---|---|
| `tests/compatibility_matrix.rs` | 4-way directional CNI matrix (`Cilium↔Cilium`, `Cilium↔Calico`, `Calico↔Cilium`, `Calico↔Calico`), teardown & `community_mesh` isolation |
| `tests/mesh_e2e.rs` | 4-cluster heterogeneous mesh lifecycle end-to-end |
| `tests/orchestra_system_reachability.rs` | Phase 15: `mycluster0` (Cilium) ↔ `mycluster1` (Calico) `orchestra-system` services, `MeshVIP` (`10.201.0.50`/`10.201.0.51`), port `1790`, nftables `inet orchestra_mesh`, FRR `/32` VIP config, DNS failover |
| `tests/wireguard_bgp_geo_mesh.rs` | WireGuard LAN/Internet UDP TX/RX, all BGP sessions `Established`, and 4-region cross-geographical mesh failover |

> **CIDR validation:** `ClusterRegistry` rejects joining any cluster whose `podCIDR` **or** `serviceCIDR` overlaps an existing cluster. When using `/12` Service CIDRs, step the second octet by `16` (`10.96.0.0/12`, `10.112.0.0/12`, `10.128.0.0/12`, `10.144.0.0/12`).

---

## Least-Privilege Mesh Agent Runtime (`templates/mesh-agent-daemonset.yaml`)

Each participating cluster runs an `orchestra-mesh-agent` `DaemonSet` managed by Helm:

| Resource / Field | Value / Type | Description |
|---|---|---|
| `ConfigMap.data.ORCHESTRA_CLUSTER_NAME` | String | Local cluster name (any name) |
| `ConfigMap.data.ORCHESTRA_CNI` | String | Local CNI plugin (`cilium` or `calico`; validated at Helm render time) |
| `ConfigMap.data.ORCHESTRA_MESH_IFACE` | String | WireGuard tunnel interface (default `orch-net0`) |
| `ConfigMap.data.ORCHESTRA_MESH_WIREGUARD_PORT` | Integer | WireGuard UDP listen port (`51820`) |
| `ConfigMap.data.ORCHESTRA_MESH_TRUST_DOMAIN` | String | Trust/DNS domain (`mesh.local`) |
| `ConfigMap.data.ORCHESTRA_COMMUNITY_MESH_ENABLED` | Boolean string | Optional federation toggle (`"false"` by default) |
| `env.ORCHESTRA_METRICS_ADDR` | String | HTTP bind address for `/metrics`, `/bgp`, `/wireguard/pubkey`, and `/healthz` (default `0.0.0.0:9090`) |
| `env.ORCHESTRA_PEER_DISCOVERY_PORT` | Integer | Optional override port for WireGuard pubkey auto-detection (defaults to metrics port `9090`) |
| `DaemonSet.spec.template.spec.hostNetwork` | `true` | Shares host network namespace for WireGuard & eBPF hooks |
| `DaemonSet.spec.template.spec.dnsPolicy` | `ClusterFirstWithHostNet` | Preserves cluster DNS resolution with `hostNetwork: true` |
| `containers[0].image` | `orchestra-mesh:1.1` | Built from `deployments/docker/Dockerfile.mesh` (`--target mesh-runtime`) |
| `containers[0].ports[0]` | `51820/UDP` (`hostPort: 51820`) | WireGuard inter-cluster tunnel endpoint |
| `containers[0].securityContext.privileged` | `false` | Least-privilege runtime (no broad privileged mode) |
| `containers[0].securityContext.allowPrivilegeEscalation` | `false` | Disables privilege escalation |
| `containers[0].securityContext.capabilities.drop` | `["ALL"]` | Drops all default Linux capabilities |
| `containers[0].securityContext.capabilities.add` | `["NET_ADMIN", "BPF", "PERFMON", "IPC_LOCK"]` | Minimum capabilities for Netlink, WireGuard, and isolated eBPF |
| `volumeMounts` (`bpf-fs`) | `/sys/fs/bpf` | Host BPF filesystem (Orchestra pins strictly under `/sys/fs/bpf/orchestra/mesh/`) |

---

## Optional Community Mesh (`community_mesh`)

`community_mesh` provides optional provider-mesh federation for existing Cilium Cluster Mesh or Calico/Tigera multi-cluster domains. It is **disabled by default** and never required by core Orchestra Mesh. Enabling it renders `templates/community-mesh-configmap.yaml` (`orchestra-community-mesh`):

```bash
helm upgrade --install orchestra ./deployments/kubernetes/orchestra \
  -n orchestra-system \
  -f ./deployments/kubernetes/mesh-values.yaml \
  --set mesh.agent.clusterName=mycluster0 \
  --set mesh.agent.cni=cilium \
  --set community_mesh.enabled=true
```

| Field | Type | Default | Description |
|---|---|---|---|
| `community_mesh.enabled` | Boolean | `false` | Enable optional provider-mesh federation |
| `community_mesh.vrfTable` | Integer | `300` | Dedicated VRF/routing table for cross-domain routes |
| `community_mesh.domains` | Array | `[]` | External Cilium Cluster Mesh / Calico/Tigera domains |
| `community_mesh.gateway` | Object | `{enabled: false}` | Federation gateway endpoint & optional WireGuard port (`51821`) |
| `community_mesh.routeAuthorization` | Array | `[]` | Explicit inter-domain prefix allowlists (default-deny) |

---

## Troubleshooting & Verification

### Forwarding `mesh.local` in CoreDNS (instead of `/etc/resolv.conf`)

Linux `/etc/resolv.conf` cannot forward a single domain only — forwarding `. /etc/resolv.conf` sends all queries upstream and can cause DNS loops inside Kubernetes Pods. Add a dedicated CoreDNS stub-domain block for `mesh.local` in `kube-system/coredns` while keeping explicit external upstreams in the root `.:53` block:

```corefile
.:53 {
    errors
    health
    kubernetes cluster.local in-addr.arpa ip6.arpa {
        pods insecure
        fallthrough in-addr.arpa ip6.arpa
    }
    forward . 8.8.8.8 1.1.1.1
    cache 30
}

mesh.local:53 {
    errors
    cache 30
    forward . <ORCHESTRA_MESH_DNS_IP>:<PORT>
}
```

Then restart CoreDNS:

```bash
kubectl rollout restart deployment/coredns -n kube-system
```

### Live Mesh Checks

```bash
# Inspect live Mesh and MeshVIP state
kubectl get mesh,meshvip,svc -n orchestra-system
kubectl get mesh orchestra-mesh -n orchestra-system -o jsonpath='{.status}' && echo ""
kubectl get meshvip orchestra-mesh-vip -n orchestra-system -o jsonpath='{.status}' && echo ""

# Restart mesh-agent pods after updating the image
kubectl rollout restart daemonset/orchestra-mesh-agent -n orchestra-system

# Inspect the local WireGuard public key and BGP state on an agent pod
AGENT_POD=$(kubectl get pod -n orchestra-system -l app.kubernetes.io/component=mesh-agent -o jsonpath='{.items[0].metadata.name}')
kubectl exec -n orchestra-system "$AGENT_POD" -- curl -s http://127.0.0.1:9090/wireguard/pubkey
kubectl exec -n orchestra-system "$AGENT_POD" -- curl -s http://127.0.0.1:9090/bgp
kubectl exec -n orchestra-system "$AGENT_POD" -- wg show orch-net0
```
