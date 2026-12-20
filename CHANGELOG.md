# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).


## [1.1.1] - 2026-12-20  (patch - orchestra-mesh to fix errors )     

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










## [1.1.0] - 2026-12-18 (minor updates)

### Added
- **Multi-Cluster, Multi-CNI Mesh Manifests**: Added `deployments/kubernetes/mesh-values.yaml`, `deployments/kubernetes/orchestra-mesh-agent-calico.yaml`, and `deployments/kubernetes/orchestra-mesh-agent-cilium.yaml` for deploying `orchestra-mesh:1.1` across Calico and Cilium clusters.
- **`orchestra ebpf enable` CLI & gRPC**: Added `EbpfService.EnableEbpf` RPC in `proto/orchestra/ebpf/v1/ebpf.proto`, `orchestra-daemon`, and `orchestra ebpf enable [--interface <IFACE>]` in `orchestra-cli`.
- **Mesh Container Build & Compose Profile**: Added `mesh-runtime` stage in `deployments/docker/Dockerfile`, `scripts/build_mesh.sh`, `setup.sh --mesh-image`, and the `mesh` profile in `deployments/docker/docker-compose.yml` (`orchestra-daemon:1.1` and `orchestra-mesh:1.1`).
- **Example Mesh Configs**: Added `configs/examples/mesh.yaml` and `configs/examples/mesh-values.yaml`.

### Changed
- **Helm Chart & CI Values**: Updated `deployments/kubernetes/orchestra/values.yaml` and `ci/test-values.yaml` with `mesh.clusters` (`src_*` / `dst_*` topology, CIDRs, imports/exports) and `ebpf.enabled: true`.
- **Docs & GitHub Workflows**: Updated `docs/configuration/schema.md`, `docs/user-guide/helm-deployment.md`, `docs/user-guide/cni-integration.md`, `docs/user-guide/cli-reference.md`, and `.github/workflows/` (`build-images.yml` runtime/mesh image builds and `ci.yml` Helm lint).





## [1.1.0] - 2026-12-18 (minor updates)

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

