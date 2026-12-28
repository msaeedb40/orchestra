# CNI Integration & Network Modes

Orchestra supports multiple Container Network Interface (CNI) plugins and coordinates them with its native eBPF service dataplane. The CNI handles **pod networking**; the service proxy mode controls **Service ClusterIP load balancing** — these are independent choices.

## Cilium (Default)

`cilium` is the default eBPF-native CNI for all new Orchestra clusters, deployed with `kubeProxyReplacement=true` and `kubeProxyMode=none` (`--skip-phases=addon/kube-proxy`).

**Characteristics:**
- In-kernel eBPF pod routing and socket-level service load balancing (`kubeProxyReplacement=true`)
- No `kube-proxy` DaemonSet deployed
- Full Kubernetes `NetworkPolicy` and `CiliumNetworkPolicy` enforcement

**Example:**
```bash
orchestra cluster create dev --cni cilium --proxy-mode none
```

---

## Calico (Alternative)

`calico` is the alternative CNI for Orchestra clusters, supporting BGP / pure IP routing, enterprise network policy enforcement, and compatibility with all three service proxy modes (`none`, `cni`, and `orchestra` eBPF proxy).

**Characteristics:**
- BGP / pure IP routing with optional Calico eBPF dataplane
- Full Kubernetes `NetworkPolicy` and `GlobalNetworkPolicy` enforcement
- Compatible with Orchestra's in-kernel eBPF service proxy (`--proxy-mode orchestra`)
- Isolated CNI paths (`/etc/calico-cni/net.d/` and `/opt/calic-cni/bin/`)

**Example:**
```bash
# With Orchestra eBPF service dataplane
orchestra cluster create dev --cni calico --proxy-mode orchestra

# Or with Calico's built-in eBPF proxy mode
orchestra cluster create dev --cni calico --proxy-mode cni
```

**Install Calico via Helm helper:**
```bash
./scripts/install-cni.sh calico
```

**Verify:**
```bash
kubectl get nodes
kubectl get pods -n calico-system
```

---

## Supported CNIs

| CNI Plugin | Network Topology | Compatible Proxy Modes | Best For |
| :--- | :--- | :--- | :--- |
| **`cilium`** | eBPF Native Routing | `none` ✅ `cni` ✅ *(see note)* | Default — high-throughput native eBPF routing (`kubeProxyReplacement=true`) |
| **`calico`** | BGP / Pure IP Routing | `none` ✅ `cni` ✅ `orchestra` ✅ | Enterprise network policy enforcement |

> **Cilium note:** Cilium implements its own service load balancing via `kubeProxyReplacement=true`. Running Orchestra's eBPF proxy alongside Cilium would cause conflicting DNAT translations. `CniCoordinator` allows `proxy.mode = none` or `cni` when Cilium is selected and blocks `proxy.mode = orchestra` to prevent this.

### Automated Helm CNI Installation

Use [install-cni.sh](../../scripts/install-cni.sh) to install either Cilium or Calico (eBPF mode) via Helm with automatic control-plane IP detection and interactive `POD_CIDR` prompting (default `10.244.0.0/16`):

```bash
./scripts/install-cni.sh cilium
# or
./scripts/install-cni.sh calico
```

---

### Deploying Cilium 1.20.5 on Orchestra

#### 1. Create the cluster with Cilium CNI

```bash
orchestra cluster create mycluster --cni cilium --proxy-mode none --workers 2
```

Wait for the cluster to reach `Running` state and all nodes to register:

```bash
orchestra cluster get mycluster
kubectl get nodes
```

#### 2. Install Cilium (`kubeProxyReplacement=true`)

Orchestra runs `kubeadm init --skip-phases=addon/kube-proxy`, so `kube-proxy` is never deployed. Install Cilium with `kubeProxyReplacement=true`:

**Option A — Cilium CLI:**

```bash

cilium install --version 1.20.5 \
  --set kubeProxyReplacement=true \
  --set k8sServiceHost=172.25.0.2  \
  --set k8sServicePort=6443  
  

```

**Option B — Helm:**

```bash
helm repo add cilium https://helm.cilium.io
helm repo update
helm install cilium cilium/cilium --version 1.20.5 \
  --namespace kube-system \
  --set kubeProxyReplacement=true \
  --set k8sServiceHost=<CONTROL_PLANE_IP> \
  --set k8sServicePort=6443
```

Replace `<CONTROL_PLANE_IP>` with the actual IP of your control-plane node (e.g. `172.16.0.2`).

#### 3. Verify

```bash
cilium status        # All components should show OK
kubectl get nodes    # All nodes should be Ready
kubectl get pods -n kube-system  # Cilium agent, envoy, and operator running
```

> **Mount Propagation:** Orchestra node containers automatically run `mount --make-rshared /` and `mount --make-rshared /sys` at boot, which is required for Cilium's eBPF filesystem mounts (`/sys/fs/bpf`) and CNI volume propagation. Without this, Cilium Envoy pods fail with `path "/sys/fs/bpf" is mounted on "/sys" but it is not a shared or slave mount`.

> **DNS Loop Fix:** When running CoreDNS inside Orchestra nodes, the container's `/etc/resolv.conf` may point back to the CoreDNS service IP, causing a DNS forwarding loop. Fix by editing the `coredns` ConfigMap in `kube-system`: change `forward . /etc/resolv.conf` to `forward . 8.8.8.8 1.1.1.1`, and remove the `loop` plugin. Then restart CoreDNS with `kubectl rollout restart deployment coredns -n kube-system`.

---

## Service Proxy Modes

| Mode | Service dataplane | Description |
|------|------------------|-------------|
| `none` | CNI / No `kube-proxy` (Default) | Skips `kube-proxy` (`kubeProxyMode=none`); used with Cilium `kubeProxyReplacement=true` |
| `cni` | Selected CNI's built-in proxy | Explicitly delegates service routing to the CNI (`kubeProxyReplacement=true`) |
| `orchestra` | Orchestra eBPF (XDP/TC) | Orchestra owns ClusterIP DNAT in-kernel (compatible with `calico`) |

---

## eBPF Proxy Mode Architecture

Orchestra always runs `kubeadm init --skip-phases=addon/kube-proxy`, so `kube-proxy` is never deployed. When running with `proxy.mode = orchestra` (e.g. with `calico`):

1. Kubeadm skips deploying `kube-proxy`.
2. Orchestra's eBPF dataplane attaches to the bridge interface via `tc_clsact_ingress` and `xdp_ingress` hooks.
3. Service VIP NAT translation is executed in-kernel before entering the Linux network stack.
4. Connection tracking is maintained in the `orchestra_conntrack` BPF LRU hash map.

See [eBPF Dataplane](../architecture/ebpf-dataplane.md) for the full architecture.

---

## CNI + Proxy Compatibility Matrix

| CNI | `none` | `cni` proxy | `orchestra` proxy |
|-----|:------:|:-----------:|:-----------------:|
| `cilium` | ✅ (`kubeProxyReplacement=true`) | ✅ (`kubeProxyReplacement=true`) | ❌ Conflict |
| `calico` | ✅ | ✅ Calico eBPF mode | ✅ |

### CNI Paths & Mutual Exclusion

Only one primary CNI can be active per cluster (`CniCoordinator::validate_single_primary_cni`):

| CNI Provider | CNI Configuration Directory | CNI Binaries Directory |
|---|---|---|
| **Cilium (default)** | `/etc/cni/net.d/` | `/opt/cni/bin/` |
| **Calico (alternative)** | `/etc/calico-cni/net.d/` | `/opt/calic-cni/bin/` |

---

## Orchestra Mesh (Multi-Cluster Networking)

Orchestra Mesh connects multiple Kubernetes clusters into one coordinated multi-cluster network **independently of Cilium Cluster Mesh and Calico's native mesh**:

- **Provider-neutral adapters (`provider_adapters/`)**: Read-only `CiliumAdapter` and `CalicoAdapter` implement the shared `CniProviderAdapter` trait; Orchestra never modifies Cilium- or Calico-owned eBPF programs, maps, or policy engines.
- **WireGuard tunnels (`orch-*`)**: Managed independently with X25519 key generation, zero-downtime key rotation, and handshake/counter telemetry feeding health and connectivity state.
- **Native Rust BGP (`routing/bgpd`)**: Authenticated peering, CIDR overlap rejection (Pod and Service CIDRs), and route programming strictly inside dedicated Linux table `200`.
- **Isolated eBPF & firewall**: BPF objects are pinned exclusively under `/sys/fs/bpf/orchestra/mesh/{programs,maps,links,pins}` and firewall rules live under `inet orchestra_mesh`.
- **Global services & default-deny policy**: Services are exposed as `<service>.<namespace>.mesh.local` with local-cluster preference, health-aware failover, and default-deny cross-cluster authorization requiring explicit export and allow policy.
- **Container image**: Built via `deployments/docker/Dockerfile.mesh` (`--target mesh-runtime`) and `./scripts/build_mesh.sh --image` (or `./setup.sh --mesh-image`). See [Helm Deployment](helm-deployment.md#orchestra-mesh-multi-cluster-multi-cni).

---

## Network Subnet Selection

Orchestra automatically finds the first available `/16` subnet in the `172.16.0.0/12` private range (`172.16` – `172.31`) when creating a cluster network. No manual subnet configuration is required. The selection avoids any Docker networks already in use on the host.

The Docker network is named `orchestra-<cluster-name>` and labelled with `orchestra.io/cluster` and `orchestra.io/managed=true` for easy identification.

---

## Inspect Network State

```bash
orchestra network status my-cluster
orchestra network inspect my-cluster
orchestra network mode my-cluster
orchestra network endpoints my-cluster
```
