# Orchestra Helm Repository & Angular UI

Hosted on GitHub Pages (`orchestra-pg` branch) — **Latest release: `v1.2.3`**.

- **UI / Interactive Helm Builder**: https://msaeedb40.github.io/orchestra/
- **Source & Docs**: https://github.com/msaeedb40/orchestra
- **Release Notes**: https://github.com/msaeedb40/orchestra/releases/tag/v1.2.3

## Install (No Repo Clone Required)

```bash
helm repo add orchestra https://msaeedb40.github.io/orchestra/
helm repo update

helm upgrade --install orchestra orchestra/orchestra \
  --version 1.2.3 \
  -n orchestra-system --create-namespace \
  --set mesh.agent.clusterName=<cluster-name> \
  --set mesh.agent.cni=<cilium|calico> \
  --set mesh.spec.transport.tunnelInterface=orch-net0 \
  --set mesh.spec.transport.wireguardPort=51820 \
  --set mesh.spec.routing.bgp.enabled=true \
  --set mesh.vip.enabled=true \
  --set containerd.socketPath=/run/containerd/containerd.sock \
  --set docker.mode=none
```

## Available Chart Versions

| Version | Chart Archive |
|---|---|
| `1.2.3` *(latest)* | `orchestra-1.2.3.tgz` |
| `1.2.2` | `orchestra-1.2.2.tgz` |
| `1.2.1` | `orchestra-1.2.1.tgz` |

## What's New in `v1.2.3`

- **`containerd` Socket Detection**: Uses `/run/containerd/containerd.sock` with startup detection across `orchestrad`, `orchestra-mesh`, `setup.sh`, and `scripts/preflight.sh`.
- **Lazy Docker Fallback (`docker.mode=none`)**: Allows `orchestrad` to run in-cluster on `containerd`-only nodes without `/var/run/docker.sock`.
- **Live `MeshVIP` Reconciliation**: Reconciles `meshvips.mesh.orchestra.io/v1alpha1` (`mvip`), respects `preferredIP` / `localASN` / `peerASN`, creates/patches Kubernetes `Service`s with `spec.externalIPs` in `orchestra-system`, and patches `meshvips/status`.
- **CRD Schema Documentation**: Full `description:` text on all `Mesh` and `MeshVIP` fields (`kubectl explain mesh.spec`, `kubectl explain meshvip.spec`).
- **Live WireGuard & Table `200` Routing**: Brings up `orch-net0` (UDP `51820`, MTU `1412`), programs table `200` policy rules/routes, and reconciles peers via `endpoint.publicKey` and `endpoint.persistentKeepalive` (default `25s`).
- **Native Rust `bgpd` Listener & `/bgp` Endpoint**: Listens on TCP `179` (`NET_BIND_SERVICE`), advertises Pod CIDRs + MeshVIP `/32`s into `rib_out`, and exposes live JSON state at `GET :9090/bgp`.

## Quick Verification

```bash
kubectl get pods,svc,mesh,meshvip -n orchestra-system
kubectl explain mesh.spec
kubectl explain meshvip.spec
kubectl logs -n orchestra-system -l app.kubernetes.io/component=mesh-agent --tail=20
```
