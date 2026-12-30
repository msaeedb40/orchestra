# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).


## [1.2.6] - 2026-12-30 (patch update)

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v1.2.5...v1.2.6

### issues
- `meshskill.md` conflicted between native Rust `bgpd` and FRRouting (FRR) as the BGP engine, and between optional vs. primary Orchestra eBPF dataplane behavior.
- `MeshControlPlane::join_cluster` assigned `local_asn.saturating_add(1)` to every peer, causing duplicate peer ASNs in multi-cluster topologies.
- `orchestra-mesh` lacked explicit CNI version-range validation, Calico BGP port `179` collision checks, WireGuard MTU/underlay recursion guards, node-level identities/CRL audit logs, `mesh.local` DNS zone guarding, weighted load balancing, export+import policy gating, CRD `finalizers`, and `ReconcileBackoff`.
- Helm `values.yaml`, `ci/test-values.yaml`, `mesh-agent-daemonset.yaml`, and `mesh-agent-configmap.yaml` defaulted BGP port to `179`, risking collision with Calico BGP.
- `orchestra-system` cross-CNI reachability (`mycluster0` Cilium ↔ `mycluster1` Calico + `MeshVIP`) and WireGuard LAN/Internet + multi-region BGP mesh lacked dedicated integration tests.

### Fixed
- **BGP Engine Abstraction & Isolated FRR Adapter (`710c385`)**: Added engine-agnostic `BgpEngine` trait and `BgpEngineKind` (`NativeBgpd`, `Frr`) in `routing/engine.rs`; implemented isolated `FrrConfig`, `FrrEngine`, and atomic `FrrSupervisor` under `/run/orchestra/mesh/frr` (`routing/frr/`); fixed peer ASN allocation with `allocate_peer_asn()`.
- **Core Mesh Phases 1–13 (`710c385`)**:
  - `ClusterMeshStatus::{Leaving, Removed}`, heartbeat tracking/TTL expiry (`cluster_registry`), `MeshTopologyMode`, `DisconnectPolicy`, and monotonic `desired_state_version` (`control_plane`).
  - `NodeIdentity` with cluster cascade revocation (`identity`) and CRL fingerprint tracking + `TrustAuditEvent` log (`trust`).
  - Pinned CNI compatibility matrix (`Cilium 1.14–1.17`, `Calico 3.26–3.29`) and `validate_calico_bgp_port()` rejecting port `179` (`provider_adapters`).
  - Dual-stack `compute_tunnel_mtu()` and `validate_no_endpoint_recursion()` wired into `configure_peer()` (`tunnel/wireguard.rs`).
  - `ORCHESTRA_FWMARK`, `is_supported_cni_pair()`, `verify_bidirectional_path()` (`forwarding`), and `DataplaneAttachMode::BaselineFallback` (`data_plane`).
  - `is_mesh_local_domain()` DNS hijack guard (`service_discovery/dns.rs`), `LoadBalancer::select_weighted_endpoint()`, `PolicyDecision` + `authorize_exported_and_imported()`, `MESH_FINALIZER` + `ReconcileBackoff`, `ReadinessSummary` + `policy_denies_total`/`dns_queries_total` metrics, and `community_mesh` VRF collision / orphan gateway guards.
- **Packaging, CI & Helm Alignment (`710c385`, `fd6a868`)**: Added opt-in `ARG INSTALL_FRR=false` in `Dockerfile.mesh` and `--with-frr` in `scripts/build_mesh.sh`; added `orchestra-mesh:1.1-frr` to `build-images.yml` and explicit `cargo test -p orchestra-mesh` to `test.yml`; updated Helm `values.yaml`, `ci/test-values.yaml`, `mesh-agent-daemonset.yaml`, and `mesh-agent-configmap.yaml` to default BGP port `1790`, `engine: native-bgpd`, `topology: gateway`, and `disconnectPolicy: retain-last-known-good`.
- **Integration Tests & Lint Fixes (`1374187`, `89dfc65`, `b0e064f`, `99ea175`, `eec4fc9`, `c35856d`)**: Added `tests/orchestra_system_reachability.rs` (Phase 15: `mycluster0` Cilium ↔ `mycluster1` Calico, `MeshVIP` `10.201.0.50`/`10.201.0.51`, nftables, FRR `/32` VIP, DNS failover) and `tests/wireguard_bgp_geo_mesh.rs` (WireGuard LAN/Internet UDP TX/RX, all BGP `Established`, 4-region geo mesh); fixed `cargo fmt` diffs and duplicate test/import definitions.
- **Release & Pages**: Bumped Helm `Chart.yaml` (`version`/`appVersion`) to `1.2.6`, `.github/workflows/release.yml` default `release_tag` to `v1.2.6`, and `docs-site/src/app/app.ts` version to `v1.2.6`.

### Security Audit
- All GitHub Actions **Security Audit** workflows passed on `mybuilds`, `security-check-orchestra`, and `main`.

### Testing
- `orchestra-mesh`: **61 / 61 tests passed** (`55` unit + `2` `compatibility_matrix` + `1` `mesh_e2e` + `1` `orchestra_system_reachability` + `2` `wireguard_bgp_geo_mesh`).
- `cargo fmt --check` & `cargo clippy --workspace --lib -- -D warnings`: passed (0 warnings/errors).
- `helm lint deployments/kubernetes/orchestra` (default and `-f ci/test-values.yaml`): passed (`1 chart(s) linted, 0 chart(s) failed`).

### Release
- Helm Chart `orchestra` `1.2.6` (`deployments/kubernetes/orchestra/Chart.yaml`), `.github/workflows/release.yml` default tag `v1.2.6`, GitHub Pages (`orchestra-pg`), and git tag `v1.2.6`.









## [1.2.5] - 2026-12-29 (patch update)

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v1.2.4...v1.2.5

### issues
- `MeshControlPlane` and `orchestra-daemon` still used the legacy `dejoin_cluster` name and `mesh.dejoin` audit action, and shell completion lists omitted `mesh`.
- Unused in-process `conntrack` module was unconditionally compiled despite `meshskill.md` §9 recommending kernel/provider conntrack by default.
- Linux routing and WireGuard adapters lacked native Netlink (`rtnetlink` / `genetlink`) framing modules, and `bgpd`'s TCP listener only echoed raw `KEEPALIVE` headers without driving `BgpDaemon::handle_message` or syncing `Loc-RIB` to table `200`.
- Service discovery lacked a `*.mesh.local` RFC 1035 DNS responder, `orch_mesh_policy` had no CIDR/default-deny rule renderer, and teardown lacked idempotent resource cleanup helpers.
- `release.yml` default `release_tag` still pointed to `v1.2.4`, and `clippy -D warnings` flagged `ptr_arg` and `doc_lazy_continuation` in the new Netlink and matrix test files.

### Fixed
- **Phase 1 — CLI & Naming Alignment (`ec55d9f`)**: Renamed `dejoin_cluster` → `leave_cluster` across `orchestra-mesh` and `orchestra-daemon` (audit action `mesh.leave`), keeping hidden CLI aliases `deJoin`/`dejoin` and proto wire compatibility; added `mesh` to Bash, Zsh, and Fish completions.
- **Phase 2 — Native Netlink & `conntrack` Gate (`ec55d9f`)**: Feature-gated `conntrack` behind `custom-conntrack` (disabled by default); added zero-dependency Linux `rtnetlink` module (`provider_adapters/linux/netlink.rs`) and `NetlinkBackend` scoped to `orch-*`, table `200`, and priority `200`.
- **Phase 3 — Framed `bgpd` TCP Sessions (`ec55d9f`)**: Added RFC 4271 `BgpMessage` frame encoding/decoding (`encode_frame`, `decode_payload`), async `serve_inbound_peer` handler wired into `:179` with shared `RwLock<BgpDaemon>`, and `BgpDaemon::sync_loc_rib_to_backend`.
- **Phase 4 — DNS, Policy & Key Rotation (`ec55d9f`)**: Added zero-dependency RFC 1035 DNS responder for `<service>.<namespace>.mesh.local` (`service_discovery/dns.rs`), `MeshFirewallPolicyRule` / `render_policy_chain_rules` for `orch_mesh_policy`, and `TrustManager::active_and_grace_keys`.
- **Phase 5 — Hardening & Idempotent Teardown (`ec55d9f`)**: Verified least-privilege `mesh.agent.securityContext` in `values.yaml` (`privileged: false`, `allowPrivilegeEscalation: false`, `drop: [ALL]`); added `delete_mesh_nftables_table`, `cleanup_mesh_pin_dirs`, and `teardown_network_resources`.
- **Phase 6 — Compatibility Matrix & WireGuard `genetlink` (`ec55d9f`)**: Added 4-way directional CNI matrix and `community_mesh` isolation tests (`tests/compatibility_matrix.rs`), native WireGuard `genetlink` framing (`provider_adapters/linux/wg_genetlink.rs`), and live cluster helper `scripts/verify_mesh_matrix.sh`.
- **Release & Lint**: Bumped Helm `Chart.yaml` (`version`/`appVersion`) to `1.2.5` (`helm lint --strict` passed) and `release.yml` default `release_tag` to `v1.2.5`; resolved `clippy::ptr_arg` in `netlink.rs`/`wg_genetlink.rs`, `clippy::doc_lazy_continuation` in `compatibility_matrix.rs`, and formatted `orchestra-mesh` with `rustfmt`.

### Security Audit
- `cargo audit --no-fetch` (1691 advisories, 268 dependencies scanned): **0 vulnerabilities** (2 allowed `unmaintained` warnings: `chrono` `RUSTSEC-2026-0543`, `unsafe-libyaml` `RUSTSEC-2024-0449`).

### Testing
- `cargo test --workspace --no-fail-fast`: passed (exit code 0).
- `orchestra-mesh`: 33 unit tests (including `rtnetlink`, `wg_genetlink`, `bgpd` TCP session, `mesh.local` DNS, `orch_mesh_policy`, and teardown guards) + `mesh_e2e` + `compatibility_matrix` passed.
- `cargo clippy -p orchestra-mesh --all-targets -- -D warnings` & `cargo fmt --check -p orchestra-mesh`: passed.
- `helm lint --strict deployments/kubernetes/orchestra`: passed (`1 chart(s) linted, 0 chart(s) failed`).

### Benchmarks
- Not executed in offline patch verification; no hot-path regressions introduced in existing Criterion benchmark targets (`ebpf_maps`, `ipam`, `config_parsing`, `kubeadm_generation`).

### Release
- Helm Chart `orchestra` `1.2.5` (`deployments/kubernetes/orchestra/Chart.yaml`) and `.github/workflows/release.yml` default tag `v1.2.5`.
- Note: Native Rust TLS HTTP client replacement for `InClusterCurlClient` (`crd/k8s.rs`) and live multi-cluster Pod-to-Pod runs via `scripts/verify_mesh_matrix.sh` remain tracked for a networked/cluster environment.



















## [1.2.4] - 2026-12-27 (patch update)

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v1.2.3...v1.2.4

### issues
- Orchestra had no selectable runtime provider abstraction defaulting to `containerd` with optional Docker Engine support.
- `orchestra` ran as a single-replica `Deployment` instead of a per-node `DaemonSet` like `orchestra-mesh-agent`.
- `orchestra-system` lacked dedicated `mesh-agent`, headless discovery, and per-peer cross-cluster `Service` + `EndpointSlice` manifests for communicating with remote clusters.
- CI `Lint & Format` failed on `rustfmt` diffs (`eprintln!` wrapping and trailing blank lines) and `clippy::type_complexity` (`-D warnings`) in `orchestra-mesh`.
- Angular UI (`docs-site`) still referenced `v1.2.1` instead of the latest patch release.

### Fixed
- **Selectable Runtime Provider (`a340f96`)**: Added `RuntimeProviderKind` (`#[default] Containerd`, `Docker`), `ContainerdRuntimeProvider` (`CONTAINERD_SOCKET` default `/run/containerd/containerd.sock`, `CONTAINERD_NAMESPACE` default `orchestra`), and `OrchestraRuntime` enum (`from_kind`, `from_env`). Wired `--runtime <containerd|docker>` (`ORCHESTRA_RUNTIME_PROVIDER`) into `orchestra-daemon`, `RuntimeConfigSpec`, and Helm defaults (`runtime.provider: "containerd"`, `docker.mode: "none"`).
- **Orchestra DaemonSet (`30c513c`)**: Converted `templates/deployment.yaml` from `Deployment` to `DaemonSet` (`updateStrategy.type: RollingUpdate`, per-node `hostPath` when `persistence.enabled=true`) and updated `NOTES.txt`.
- **Cross-Cluster Services & `EndpointSlice`s (`fb08221`)**: Added `orchestra-mesh-agent` (`ClusterIP`), `orchestra-mesh-headless` (`clusterIP: None`, `publishNotReadyAddresses: true`), and per-peer `<peer>-mesh` `Service` + `discovery.k8s.io/v1` `EndpointSlice` templates in `templates/service.yaml` exposing `51820/UDP`, `179/TCP`, and `9090/TCP`.
- **CI Lint & Format Fixes (`38e00bc`, `30c513c`)**: Fixed `rustfmt` wrapping and trailing blank lines across `orchestra-mesh` and `orchestra-runtime`, and resolved `clippy::type_complexity` with `type CrPeerMeta`.
- **Angular UI & Release (`b794632`)**: Updated `docs-site/src/app/app.ts` to include BGP, `MeshVIP`, `/run/containerd/containerd.sock`, and `docker.mode=none`; bumped `Chart.yaml`, `release.yml`, and UI version to `v1.2.4`.




## [1.2.3] - 2026-12-27 (patch update)

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v1.2.2...v1.2.3

### issues
- Wrong `containerd` socket path (`/var/containerd/containerd.sock` instead of `/run/containerd/containerd.sock`) and no startup detection in `orchestrad` / `orchestra-mesh` / `setup.sh` / `scripts/preflight.sh`.
- `orchestrad` exited on startup when deployed in-cluster on `containerd`-only nodes without `/var/run/docker.sock`.
- `MeshVIP` CRs were not reconciled live by `orchestra-mesh-agent`, `preferredIP` / `localASN` / `peerASN` fields suffered from serde `camelCase` casing mismatches (`preferredIp`, `localAsn`, `peerAsn`), and corresponding Kubernetes `Service`s were not created in `orchestra-system`.
- `Mesh` and `MeshVIP` CRDs lacked field `description:` metadata for `kubectl explain`.
- WireGuard interface (`orch-net0`), peer configuration (`wg set ... peer`), routing table `200` routes, and native Rust `bgpd` TCP listener (`:179`) were not wired into the `orchestra-mesh-agent` reconciliation loop.
- `orchestra-mesh` logs were silent because `tracing-subscriber` was not a direct dependency in `crates/orchestra-mesh/Cargo.toml`.

### Fixed
- **containerd Socket Path & Detection (`e47c329`)**: Replaced `/var/containerd/containerd.sock` with `/run/containerd/containerd.sock` across Helm values/templates, CI, docs, and scripts; added startup socket checks in `orchestrad`, `orchestra-mesh`, `setup.sh` (`detect_containerd()`), and `scripts/preflight.sh`.
- **Lazy Docker Fallback (`8cffc93`)**: Added `DockerClient::connect_lazy()` in `orchestra-runtime` and fallback in `orchestra-daemon` so `orchestrad` runs in `containerd`/mesh-only mode when `--set docker.mode=none` is used.
- **Live `MeshVIP` Reconciliation & Service Creation (`8cffc93`, `f52d007`)**: Wired `MeshVIP` CR listing and `meshvips/status` patching into `orchestra-mesh-agent`, fixed `preferredIP`/`localASN`/`peerASN` serde rename/alias attributes, added `InClusterCurlClient::ensure_meshvip_service()` to create/patch `ClusterIP` Services with `spec.externalIPs` in `orchestra-system`, and expanded `ClusterRole/orchestra-mesh-agent` RBAC for `services`.
- **CRD Schema Docs (`b1afd7c`)**: Added `description:` text to every field in `crds/mesh.yaml` and `crds/meshvip.yaml` for `kubectl explain`, and updated `README.md`, `docs/user-guide/helm-deployment.md`, and CI checks.
- **Live WireGuard Dataplane & Peer Reconciliation (`297d15e`, `b502cc4`)**: Wired `ensure_interface()` (`orch-net0`, UDP `51820`, MTU `1412`), table `200` policy rules/routes (remote Pod CIDRs + remote MeshVIP `/32`s), and `configure_peer()` (with new `endpoint.publicKey` & `endpoint.persistentKeepalive` CRD fields and `ORCHESTRA_PEER_<NAME>_PUBKEY` env fallback) into `orchestra-mesh-agent`.
- **Native Rust `bgpd` TCP Listener & `/bgp` Endpoint (`b502cc4`)**: Wired `tokio::net::TcpListener` on `0.0.0.0:179` with RFC 4271 keepalive framing, added `BgpStatusSnapshot` / `status_snapshot()` / `summary_line()`, exposed live JSON state at `GET :9090/bgp` (peers, established sessions, `loc_rib`, `rib_out`), and added `NET_BIND_SERVICE` to `mesh.agent.securityContext.capabilities.add` in Helm `values.yaml`.
- **Release & CI Packaging**: Bumped Helm `Chart.yaml` and `release.yml` default `release_tag` to `v1.2.3`, and added `NET_BIND_SERVICE`, `publicKey`, and `persistentKeepalive` assertions to `.github/workflows/ci.yml`.





## [1.2.2] - 2026-12-26 (patch update)

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v1.2.1...v1.2.2


### Added
- **`containerd` Socket Mount**: Added `containerd.enabled` (`true`) and `containerd.socketPath` (`"/run/containerd/containerd.sock"`) to Helm values (`values.yaml`, `mesh-values.yaml`, `ci/test-values.yaml`), mounted as a `hostPath` (`type: Socket`) volume in both `orchestrad` and `orchestra-mesh-agent`, with `CONTAINERD_SOCKET` exposed via both ConfigMaps.
- **`MeshVIP` CRD (`meshvips.mesh.orchestra.io/v1alpha1`)**: Added `deployments/kubernetes/orchestra/crds/meshvip.yaml` (short name `mvip`), RBAC rules in `mesh-agent-rbac.yaml`, and Rust pool allocation/reconciliation in `crates/orchestra-mesh/src/crd/meshvip.rs` for sharing IPv4 VIP pools (CIDR or `start-end` ranges) across clusters for services in `orchestra-system`.
- **Explicit BGP & WireGuard Configuration**: Added `mesh.spec.transport.enabled` (`true`) and `mesh.spec.routing.bgp` (`enabled: true`, `localASN: 64512`, `peerASN: 64513`, `port: 179`) to `Mesh` CRD, Helm values, `ConfigMap`, `Deployment`, `DaemonSet`, and `Service` templates.
- **Helm Chart Packaging in Releases**: Updated `.github/workflows/release.yml` to install Helm, lint and package `deployments/kubernetes/orchestra` (`orchestra-1.2.2.tgz`), copy `mesh-values.yaml`, generate checksums, and upload them as GitHub Release assets for no-clone installs.
- **Angular 22 UI/UX Site & Helm Pages Repo**: Added `docs-site/` with an interactive 3D Orchestra dataplane traffic flow visualization (BGP arc, scenarios, presets, telemetry), overview/persona guides, CSP/XSRF/accessibility hardening, and `.github/workflows/helm-pages.yml` publishing both the UI and Helm repository to `orchestra-pg` (`https://msaeedb40.github.io/orchestra/`).
- **CI Helm Verification**: Added `security-check-orchestra` branch coverage and assertions in `.github/workflows/ci.yml` verifying `containerd`, `MeshVIP`, BGP, and WireGuard rendering.
- **Setup & Daemon Image Tooling**: Integrated `scripts/load-images.sh` via `./setup.sh --load-images [--cluster <NAME>]` and wired `./setup.sh --daemon-image` via `scripts/build_orchestra_daemon.sh`.
- **Cluster Lifecycle & Helper Modules**: Added lifecycle, signal handling, API, and Kubernetes helper improvements (`cbe136c`).

### Fixed
- Fixed `setup.sh --node-version <ver|all>` so it works both standalone and with `--build`, strips a leading `v` prefix (e.g. `v1.37.1` → `1.37.1`), and handles `all` cleanly without failing `docker image inspect`.
- Wired BGP peering session registration/establishment (`Start` → `TcpConnected` → `Open` → `Keepalive` → `Update`) into `MeshControlPlane::join_cluster()` and peer cleanup into `dejoin_cluster()` so `bgpd` stays in sync with WireGuard tunnels.
- Guarded `ServiceMonitor` template rendering when the Prometheus Operator CRD is not installed.
- Replaced placeholder checkout step in `.github/workflows/release.yml` with native `x86_64` binary installation and `./setup.sh --check` verification.
- Fixed `docs-site` strict CSP styling by disabling `inlineCritical` CSS and aligned footer link contrast.

### Changed
- Bumped Helm `Chart.yaml` `version` and `appVersion` to `1.2.2`.
- Updated `README.md` and `docs/user-guide/helm-deployment.md` with no-clone Helm install commands, `containerd` socket mounts, `MeshVIP` CRD usage, BGP/WireGuard defaults, and `./setup.sh --node-version` examples.
- Consolidated `deployments/kubernetes/orchestra/values.yaml` defaults for `security` and `observability` and formatted Rust sources with `cargo fmt`.

---

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v1.2.1...main

### Added
- **`containerd` Socket Mount**: Added `containerd.enabled` (`true`) and `containerd.socketPath` (`"/run/containerd/containerd.sock"`) to Helm values (`values.yaml`, `mesh-values.yaml`, `ci/test-values.yaml`), mounted as a `hostPath` (`type: Socket`) volume in both `orchestrad` and `orchestra-mesh-agent`, with `CONTAINERD_SOCKET` exposed via both ConfigMaps.
- **`MeshVIP` CRD (`meshvips.mesh.orchestra.io/v1alpha1`)**: Added `deployments/kubernetes/orchestra/crds/meshvip.yaml` (short name `mvip`), RBAC rules in `mesh-agent-rbac.yaml`, and Rust pool allocation/reconciliation in `crates/orchestra-mesh/src/crd/meshvip.rs` for sharing IPv4 VIP pools (CIDR or `start-end` ranges) across clusters for services in `orchestra-system`.
- **Explicit BGP & WireGuard Configuration**: Added `mesh.spec.transport.enabled` (`true`) and `mesh.spec.routing.bgp` (`enabled: true`, `localASN: 64512`, `peerASN: 64513`, `port: 179`) to `Mesh` CRD, Helm values, `ConfigMap`, `Deployment`, `DaemonSet`, and `Service` templates.
- **Helm Chart Packaging in Releases**: Updated `.github/workflows/release.yml` to install Helm, lint and package `deployments/kubernetes/orchestra` (`orchestra-1.2.2.tgz`), copy `mesh-values.yaml`, generate checksums, and upload them as GitHub Release assets for no-clone installs.
- **Angular 22 UI/UX Site & Helm Pages Repo**: Added `docs-site/` with an interactive 3D Orchestra dataplane traffic flow visualization (BGP arc, scenarios, presets, telemetry), overview/persona guides, CSP/XSRF/accessibility hardening, and `.github/workflows/helm-pages.yml` publishing both the UI and Helm repository to `orchestra-pg` (`https://msaeedb40.github.io/orchestra/`).
- **CI Helm Verification**: Added `security-check-orchestra` branch coverage and assertions in `.github/workflows/ci.yml` verifying `containerd`, `MeshVIP`, BGP, and WireGuard rendering.
- **Setup & Daemon Image Tooling**: Integrated `scripts/load-images.sh` via `./setup.sh --load-images [--cluster <NAME>]` and wired `./setup.sh --daemon-image` via `scripts/build_orchestra_daemon.sh`.
- **Cluster Lifecycle & Helper Modules**: Added lifecycle, signal handling, API, and Kubernetes helper improvements (`cbe136c`).

### Fixed
- Fixed `setup.sh --node-version <ver|all>` so it works both standalone and with `--build`, strips a leading `v` prefix (e.g. `v1.37.1` → `1.37.1`), and handles `all` cleanly without failing `docker image inspect`.
- Wired BGP peering session registration/establishment (`Start` → `TcpConnected` → `Open` → `Keepalive` → `Update`) into `MeshControlPlane::join_cluster()` and peer cleanup into `dejoin_cluster()` so `bgpd` stays in sync with WireGuard tunnels.
- Guarded `ServiceMonitor` template rendering when the Prometheus Operator CRD is not installed.
- Replaced placeholder checkout step in `.github/workflows/release.yml` with native `x86_64` binary installation and `./setup.sh --check` verification.
- Fixed `docs-site` strict CSP styling by disabling `inlineCritical` CSS and aligned footer link contrast.

### Changed
- Bumped Helm `Chart.yaml` `version` and `appVersion` to `1.2.2`.
- Updated `README.md` and `docs/user-guide/helm-deployment.md` with no-clone Helm install commands, `containerd` socket mounts, `MeshVIP` CRD usage, BGP/WireGuard defaults, and `./setup.sh --node-version` examples.
- Consolidated `deployments/kubernetes/orchestra/values.yaml` defaults for `security` and `observability` and formatted Rust sources with `cargo fmt`.

---

## [1.2.1] - 2026-12-23 (Minor update)

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v1.1.1...v1.2.1

### issues fixed
- Fixed `mesh.agent.cni` default in `deployments/kubernetes/orchestra/values.yaml` (was `["",""]`) to accept `"cilium"` or `"calico"` with Helm render-time validation in `templates/mesh-agent-configmap.yaml`.
- Fixed `scripts/load-images.sh` temp tarball path (host `/tmp` + `mkdir -p /orchestra/images` inside node containers) so containerd `ctr -n k8s.io images import` succeeds reliably.
- Aligned `orchestra-mesh` runtime image (`deployments/docker/Dockerfile.mesh`) with `curl` for live in-cluster `Mesh` CR reads and `meshes/status` patching.
- Fixed missing Orchestra BPF pin directory initialization in `MeshAgent::start()` by calling `pins::ensure_mesh_pin_dirs()` (`/sys/fs/bpf/orchestra/mesh/{programs,maps,links,pins}`) without touching Cilium/Calico paths.
- Aligned `mycluster0` (`10.38.0.0/16`) and `mycluster6` (`172.25.0.2`) configuration with live cluster topology.

### added
- **Live `Mesh` CRD Reconciliation (`crates/orchestra-mesh/src/crd/`)**: Added canonical `mesh.orchestra.io/v1alpha1` types, Pod CIDR overlap validation, `MeshCrdClient` / `InClusterCurlClient`, `reconcile_from_client()`, `meshes/status` patching, and `Mesh.spec.clusters[].services.{export,import}` reconciliation.
- **Policy-Routing Rule Helpers (`provider_adapters/linux/routes.rs`)**: Added `ORCHESTRA_RULE_PRIORITY = 200`, `rule_matches_orchestra_table()`, `ensure_orchestra_rule()`, and `delete_orchestra_rule()` isolating Orchestra routes in table `200`.
- **Network Backend & WireGuard Lifecycle (`provider_adapters/linux/backend.rs`, `tunnel/wireguard.rs`, `capabilities.rs`)**: Added `NetworkBackend` / `IpWgBackend`, `WIREGUARD_MTU_OVERHEAD`, `recommended_tunnel_mtu()`, zero-downtime `rotate_peer_key()`, `RpFilterMode` / `read_rp_filter()`, and `preflight_tunnel_mtu()`.
- **Pre-Attach Hook Probe & Observability (`data_plane/hook_probe.rs`, `observability/mod.rs`)**: Added non-destructive XDP/TC hook inspection before attaching mesh hooks, Prometheus `/metrics` + `/healthz` HTTP server (`ORCHESTRA_METRICS_ADDR`, default `0.0.0.0:9090`), and structured audit logging (`orchestra_mesh::audit`).
- **Optional Community Mesh (`crates/orchestra-mesh/src/community_mesh/`, Helm `community-mesh-configmap.yaml`)**: Added provider-mesh federation module (`domain`, `gateway`, `route_authorization`, `cross_domain_routing`, `federation`, `reconciliation`) disabled by default (`community_mesh.enabled: false`).
- **Image Loader Script (`scripts/load-images.sh`)**: Added helper to save and import `orchestra-daemon` and `orchestra-mesh` images into all or cluster-filtered `orchestra-node` containers.

### updated
- Renamed CLI subcommand `orchestra mesh deJoin <cluster>` to `orchestra mesh leave <cluster>` (retaining `deJoin` and `dejoin` as hidden aliases).
- Updated `deployments/kubernetes/mesh-values.yaml`, `deployments/kubernetes/orchestra/values.yaml`, and `templates/mesh-agent-configmap.yaml` to keep `clusterName`/`cni` reusable per cluster and expose `ORCHESTRA_COMMUNITY_MESH_ENABLED`.
- Updated `README.md`, `docs/architecture/overview.md`, `docs/configuration/schema.md`, `docs/user-guide/cli-reference.md`, and `docs/user-guide/helm-deployment.md`.

### removed
- Removed the empty hyphenated placeholder directory `crates/orchestra-mesh/src/community-mesh/` (replaced by `crates/orchestra-mesh/src/community_mesh/`).

---

## [1.1.1] - 2026-12-20  (patch - orchestra-mesh to fix errors )

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v1.1.0...v1.1.1

### issues are : 
- Duplicate `mesh-runtime` stage existed in `deployments/docker/Dockerfile` alongside `deployments/docker/Dockerfile.mesh`, and `.github/workflows/build-images.yml` built `orchestra-mesh:1.1` from `Dockerfile` instead of `Dockerfile.mesh`.
- `deployments/docker/Dockerfile.mesh` did not copy transitive workspace dependencies (`orchestra-common`, `orchestra-core`, `orchestra-ebpf`, `ebpf/orchestra-ebpf-common`) and passed an unused `CMD ["agent", "run"]`.
- `orchestra-mesh` lacked provider-neutral CNI adapters, real WireGuard interface/peer lifecycle and telemetry, native Rust BGP daemon (`routing/bgpd`), BPF pin hierarchy guards, Orchestra-owned firewall table definitions, and default-deny cross-cluster policy enforcement.
- Helm values used legacy `src_*`/`dst_*` fields instead of canonical `Mesh` CRD fields, and `ClusterRegistry` only checked Pod CIDR overlaps (not Service CIDR overlaps).
- Overlapping `/12` Service CIDRs (`10.96.0.0/12` vs `10.97.0.0/12`–`10.99.0.0/12`) existed in `mymesh.yaml` and `ci/test-values.yaml`.
- `orchestra-cli` lacked `orchestra node exec` for running commands inside node containers.
- No uninstall script (`scripts/uninstall_orchestra.sh`) or standalone `build_mesh_image()` helper in `setup.sh`.

### fixes
- **Mesh Image & CI Workflows**: Removed duplicate Stage 3a `mesh-runtime` from `deployments/docker/Dockerfile`, fixed `deployments/docker/Dockerfile.mesh` to copy all workspace manifests and transitive dependencies with `cargo fetch --locked`, and updated `.github/workflows/build-images.yml` to build `orchestra-mesh:1.1` from `Dockerfile.mesh`. Updated `ci.yml`, `test.yml`, `lint.yml` to include `mybuilds`, and bumped default `release_tag` in `release.yml` to `v1.1.1`.
- **Provider Adapters & Linux Networking (Phase 1)**: Added `crates/orchestra-mesh/src/provider_adapters/` with `CniProviderAdapter`, read-only `CiliumAdapter` and `CalicoAdapter`, and Linux `/sys`/`/proc`/Netlink probes.
- **CRD Alignment & Helm Infrastructure (Phase 2)**: Added `deployments/kubernetes/orchestra/crds/mesh.yaml` and least-privilege `mesh-agent` Helm templates (`ConfigMap`, `ServiceAccount`, `ClusterRole`/`Binding`, `DaemonSet` without `privileged: true`). Migrated Helm values to canonical `Mesh` CRD fields, added Service CIDR overlap validation in `ClusterRegistry`, and fixed `/12` Service CIDRs to non-overlapping ranges (`10.96.0.0/12`, `10.112.0.0/12`, `10.128.0.0/12`, `10.144.0.0/12`).
- **WireGuard Tunnel Lifecycle & Rotation (Phase 3)**: Added `tunnel/wireguard.rs` (`orch-*` interface guard, `ensure_interface`, `configure_peer`, `remove_peer`, `parse_wg_dump`), `WireGuardPreflight`, `WireGuardKeyPair`, zero-downtime key rotation in `TrustManager`, and handshake/counter telemetry in `HealthManager` and `ConnectivityManager`.
- **Native Rust BGP Daemon (Phase 4)**: Added `crates/orchestra-mesh/src/routing/bgpd/` (FSM, RFC 4271 framing, RIB-In/Loc-RIB/RIB-Out, peer auth and CIDR filtering) and Orchestra-isolated route table `200` helpers.
- **Isolated eBPF Dataplane & Firewall (Phase 5)**: Added `data_plane/pins.rs` enforcing `/sys/fs/bpf/orchestra/mesh/{programs,maps,links,pins}`, `data_plane/firewall.rs` (`inet orchestra_mesh`), `MeshTunnelKey`/`MeshTunnelValue`/`MeshTelemetryCounters` map ABIs, and `ebpf/orchestra-ebpf-programs/src/mesh.rs`.
- **Agent Daemon, Discovery & Default-Deny Policy (Phase 6)**: Switched `PolicyManager` default to `Deny` with `authorize_exported`, added MCS export/import helpers and `resolve_fqdn` (`<service>.<namespace>.mesh.local`), and upgraded `orchestra-mesh/src/main.rs` to a long-running reconciled `tokio` daemon.
- **End-to-End Verification (Phase 7)**: Added 4-cluster heterogeneous Cilium/Calico integration test in `crates/orchestra-mesh/tests/mesh_e2e.rs`.

### other changes
- Added `orchestra node exec -it <node> -- sh` (also supporting `- sh` and `sh`) in `orchestra-cli`.
- Added `scripts/uninstall_orchestra.sh` (supporting `--purge`, `--remove-images`, `-y`/`--yes`) and wired `--uninstall` and `build_mesh_image()` into `setup.sh`.

---


## [1.1.0] - 2026-12-18 (minor updates)

**Full Changelog**: https://github.com/msaeedb40/orchestra/compare/v0.1.0...v1.1.0

### Added
- **Multi-Cluster, Multi-CNI Mesh Manifests**: Added `deployments/kubernetes/mesh-values.yaml`, `deployments/kubernetes/orchestra-mesh-agent-calico.yaml`, and `deployments/kubernetes/orchestra-mesh-agent-cilium.yaml` for deploying `orchestra-mesh:1.1` across Calico and Cilium clusters.
- **`orchestra ebpf enable` CLI & gRPC**: Added `EbpfService.EnableEbpf` RPC in `proto/orchestra/ebpf/v1/ebpf.proto`, `orchestra-daemon`, and `orchestra ebpf enable [--interface <IFACE>]` in `orchestra-cli`.
- **Mesh Container Build & Compose Profile**: Added `mesh-runtime` stage in `deployments/docker/Dockerfile`, `scripts/build_mesh.sh`, `setup.sh --mesh-image`, and the `mesh` profile in `deployments/docker/docker-compose.yml` (`orchestra-daemon:1.1` and `orchestra-mesh:1.1`).
- **Example Mesh Configs**: Added `configs/examples/mesh.yaml` and `configs/examples/mesh-values.yaml`.

### Changed
- **Helm Chart & CI Values**: Updated `deployments/kubernetes/orchestra/values.yaml` and `ci/test-values.yaml` with `mesh.clusters` (`src_*` / `dst_*` topology, CIDRs, imports/exports) and `ebpf.enabled: true`.
- **Docs & GitHub Workflows**: Updated `docs/configuration/schema.md`, `docs/user-guide/helm-deployment.md`, `docs/user-guide/cni-integration.md`, `docs/user-guide/cli-reference.md`, and `.github/workflows/` (`build-images.yml` runtime/mesh image builds and `ci.yml` Helm lint).

## [1.1.0] - 2026-12-16

### Added
- **Orchestra Mesh (`orchestra-mesh`)**: Independent, CNI-agnostic, eBPF-coordinated multi-cluster networking system connecting heterogeneous Cilium and Calico clusters via WireGuard tunnels, global service discovery (`<service>.<namespace>.mesh.local`), SPIFFE-style identity/trust, cross-cluster access policies, and health-aware failover.
- **Mesh gRPC & CLI (`orchestra mesh`)**: Added `MeshService` in `orchestra-api` / `orchestra-daemon` and CLI subcommands (`enable`, `init`, `join`, `deJoin`, `disable`, `status`, `services list`, `routes list`, `connectivity status`).
- **Cluster Bulk Cleanup**: Added `orchestra clusters delete --all` and full Docker node container & network cleanup on `cluster delete`.
- **CNI Ownership & Paths**: Added `ProgramOwner` (`Orchestra`, `Cilium`, `Calico`) protection in `orchestra-ebpf` and CNI path/mutual-exclusion rules in `orchestra-network`.
- **Helm CNI Installer**: Added `scripts/install-cni.sh` supporting Cilium (`kubeProxyReplacement=true`) and Calico (`linuxDataplane=BPF`) with interactive `POD_CIDR` prompting (`10.244.0.0/16` default).

### Changed
- **Observability & Security**: Wired `MetricsRegistry` and `EventCollector` (`orchestra-observability`) into `orchestra-daemon` and expanded `orchestra-security` audit logging to mesh operations.
- **Helm Chart (`deployments/kubernetes/orchestra`)**: Added `mesh`, `security`, and `observability` values, WireGuard UDP port exposure, and updated `NOTES.txt`.
- **Documentation & CI**: Updated `docs/`, `README.md`, and `.github/` workflows/templates for `v1.1.0` and `orchestra-mesh`.

### Removed
- **Kubernetes v1.34**: Removed `orchestra-node-v1.34.12` image and all `1.34` references across the workspace, CI matrix (`build-images.yml`), scripts, tests, and docs (supported versions: `v1.35.9`, `v1.36.6`, `v1.37.1`).

## [0.1.0] - 2026-11-07

### Added
- **Multi-Version Node Image Project (`images/orchestra-node`)**:
  - Multi-stage Dockerfile packaging containerd, runc, systemd, crictl, kubeadm, kubelet, and kubectl for Kubernetes versions v1.35 through v1.37.
  - Custom init entrypoint (`entrypoint.sh`) and container healthcheck script (`healthcheck.sh`).
  - Automated build script (`scripts/build-node-images.sh`).
- **Container Runtime Management (`orchestra-runtime`)**:
  - `DockerRuntimeProvider` implementing `orchestra_core::traits::RuntimeProvider`.
  - Resilient Docker socket connection, container lifecycle management, exec stream execution, and volume bindings.
- **gRPC API Contracts & IPC (`orchestra-api`)**:
  - Protocol buffer definitions (`proto/orchestra/`): `common`, `cluster`, `node`, `network`, `ebpf`, and `system`.
  - Generated Tonic modules and unified client aggregator (`OrchestraClient`).
- **Kubernetes Bootstrap Engine (`orchestra-kubernetes`)**:
  - Multi-version `kubeadm` init configuration generator with kube-proxy phase skip support.
  - Worker node join configuration generator.
  - `admin.conf` server endpoint rewriting for localhost host-port forwarding.
  - Declarative CNI manifest generation for OrchestraNet and Flannel.
  - `ClusterBootstrapper` coordinator.
- **Daemon Core (`orchestra-daemon`)**:
  - State manager (`DaemonState`) coupling SQLite database and container runtime provider.
  - High-performance gRPC server implementation (`GrpcServer`).
  - Standalone daemon binary (`orchestrad`).
- **CLI & User Experience (`orchestra-cli`)**:
  - Comprehensive Clap CLI commands for clusters, nodes, networking, eBPF, and system diagnostics.
  - Tabular, JSON, and YAML output formatters.
  - Standalone CLI binary (`orchestra`).
- **Network Engine & CNI Integration (`orchestra-network`)**:
  - `IpamPool` for IPv4 subnet reservation and allocation.
  - Linux bridge (`BridgeManager`), veth pair (`VethManager`), and netlink routing (`RouteManager`).
  - `CniCoordinator` validating compatibility and conflict avoidance between CNI plugins and eBPF proxy modes.
- **eBPF Service Dataplane (`orchestra-ebpf` & `ebpf/*`)**:
  - Shared `#![no_std]` ABI types (`ServiceKey`, `ServiceValue`, `BackendKey`, `BackendValue`, `ConntrackKey`, `ConntrackEntry`, `PacketEvent`).
  - In-kernel XDP and TC packet parsing, 5-tuple hash selection, and NAT translation logic.
  - Userspace BPF map manager (`BpfMapManager`), program registry (`ProgramManager`), and link attachment handle (`LinkManager`).
- **Observability, Metrics & Diagnostics (`orchestra-observability`)**:
  - Thread-safe Prometheus metric registry (`MetricsRegistry`).
  - Real-time domain event broadcast collector and ring buffer.
  - Structured JSON diagnostic report generator.
- **Security, Isolation & Hardening (`orchestra-security`)**:
  - Security policy engine with `StandardNode`, `RestrictedWorker`, and `Privileged` presets.
  - OCI-compliant Seccomp profile generator filtering dangerous syscalls while permitting containerized Kubernetes nodes and eBPF.
  - Cgroups v2 unified hierarchy and Linux namespace isolation auditor.
  - RBAC authorization enforcer and bearer token manager.
  - Thread-safe structured audit logger.
- **End-to-End Integration Testing (`tests/`)**:
  - Integration harness (`TestServer`) provisioning in-process gRPC server and in-memory database.
  - 13 comprehensive integration and E2E test suites covering the entire platform.
- **CI/CD, Automation & Tooling (`.github/workflows`)**:
  - GitHub Actions workflows for continuous compilation, test execution, linting (rustfmt and clippy), security audits, multi-version image builds, and multi-arch release binaries.
  - Standardized issue and pull request templates.
- **Benchmarking & Performance Profiling (`benches/`)**:
  - Criterion benchmark suites for eBPF map lookups, conntrack insertion, IPAM allocation, config parsing, and kubeadm manifest generation.
- **Documentation & Deployments (`docs/`, `deployments/`, `scripts/`)**:
  - Comprehensive architectural specifications, user guides, CLI reference, and developer guides.
  - Systemd service unit and Docker Compose deployment manifests.
  - Developer operational helper scripts (`build.sh`, `test.sh`, `lint.sh`, `build-ebpf.sh`).

---

## Full Changelog & Releases

| Release | Date | Compare / Release Link |
|---------|------|------------------------|
| `v1.2.4` | 2026-12-27 | [Release `v1.2.4`](https://github.com/msaeedb40/orchestra/releases/tag/v1.2.4) · [Compare `v1.2.3...v1.2.4`](https://github.com/msaeedb40/orchestra/compare/v1.2.3...v1.2.4) |
| `v1.2.3` | 2026-12-27 | [Release `v1.2.3`](https://github.com/msaeedb40/orchestra/releases/tag/v1.2.3) · [Compare `v1.2.2...v1.2.3`](https://github.com/msaeedb40/orchestra/compare/v1.2.2...v1.2.3) |
| `v1.2.2` | 2026-12-26 | [Release `v1.2.2`](https://github.com/msaeedb40/orchestra/releases/tag/v1.2.2) · [Compare `v1.2.1...v1.2.2`](https://github.com/msaeedb40/orchestra/compare/v1.2.1...v1.2.2) |
| `v1.2.1` | 2026-12-23 | [Release `v1.2.1`](https://github.com/msaeedb40/orchestra/releases/tag/v1.2.1) · [Compare `v1.1.1...v1.2.1`](https://github.com/msaeedb40/orchestra/compare/v1.1.1...v1.2.1) |
| `v1.1.1` | 2026-12-20 | [Release `v1.1.1`](https://github.com/msaeedb40/orchestra/releases/tag/v1.1.1) · [Compare `v1.1.0...v1.1.1`](https://github.com/msaeedb40/orchestra/compare/v1.1.0...v1.1.1) |
| `v1.1.0` | 2026-12-18 | [Release `v1.1.0`](https://github.com/msaeedb40/orchestra/releases/tag/v1.1.0) · [Compare `v0.1.0...v1.1.0`](https://github.com/msaeedb40/orchestra/compare/v0.1.0...v1.1.0) |
| `v0.1.0` | 2026-11-07 | [Release `v0.1.0`](https://github.com/msaeedb40/orchestra/releases/tag/v0.1.0) · [Commits](https://github.com/msaeedb40/orchestra/commits/v0.1.0) |

[1.2.4]: https://github.com/msaeedb40/orchestra/releases/tag/v1.2.4
[1.2.3]: https://github.com/msaeedb40/orchestra/releases/tag/v1.2.3
[1.2.2]: https://github.com/msaeedb40/orchestra/releases/tag/v1.2.2
[1.2.1]: https://github.com/msaeedb40/orchestra/releases/tag/v1.2.1
[1.1.1]: https://github.com/msaeedb40/orchestra/releases/tag/v1.1.1
[1.1.0]: https://github.com/msaeedb40/orchestra/releases/tag/v1.1.0
[0.1.0]: https://github.com/msaeedb40/orchestra/releases/tag/v0.1.0

