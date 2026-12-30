import { Component, computed, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Dataplane3dComponent } from './dataplane-3d/dataplane-3d.component';

interface FeatureCard {
  badge: string;
  title: string;
  description: string;
}

interface CliCommand {
  cmd: string;
  desc: string;
}

interface ComparisonRow {
  capability: string;
  orchestra: string;
  kind: string;
  minikube: string;
  k3s: string;
}

interface PersonaGuide {
  id: 'developer' | 'platform' | 'netsec' | 'sre';
  label: string;
  role: string;
  goal: string;
  whenToUse: string;
  manifestSnippet: string;
  manifestFile: string;
  helmSnippet: string;
  tips: string[];
}

@Component({
  selector: 'app-root',
  imports: [FormsModule, Dataplane3dComponent],
  templateUrl: './app.html',
  styleUrl: './app.css',
})
export class App {
  readonly version = 'v1.2.6';
  readonly repoUrl = 'https://github.com/msaeedb40/orchestra';
  readonly helmRepoUrl = 'https://msaeedb40.github.io/orchestra/';

  // Interactive Helm command builder state
  readonly clusterName = signal('mycluster0');
  readonly namespace = signal('orchestra-system');
  readonly cni = signal<'cilium' | 'calico'>('cilium');
  readonly tunnelInterface = signal('orch-net0');
  readonly wireguardPort = signal(51820);
  readonly bgpEngine = signal<'native-bgpd' | 'frr'>('native-bgpd');
  readonly bgpPort = signal(1790);
  readonly topology = signal<'gateway' | 'distributed'>('gateway');
  readonly disconnectPolicy = signal<'retain-last-known-good' | 'withdraw-on-timeout'>(
    'retain-last-known-good',
  );
  readonly communityMesh = signal(false);
  readonly persistence = signal(false);

  readonly menuOpen = signal(false);
  readonly copiedKey = signal<string | null>(null);
  readonly activeTab = signal<'mesh' | 'cluster' | 'ebpf'>('mesh');
  readonly activePersona = signal<'developer' | 'platform' | 'netsec' | 'sre'>('developer');
  readonly guideMode = signal<'manifest' | 'helm'>('manifest');

  readonly bgpPortConflict = computed(() => this.cni() === 'calico' && this.bgpPort() === 179);

  readonly currentPersona = computed(
    () => this.personas.find((p) => p.id === this.activePersona()) ?? this.personas[0],
  );

  readonly helmCommand = computed(() => {
    const lines = [
      'helm repo add orchestra ' + this.helmRepoUrl,
      'helm repo update',
      '',
      'helm upgrade --install orchestra orchestra/orchestra \\',
      `  -n ${this.namespace() || 'orchestra-system'} --create-namespace \\`,
      `  --set mesh.agent.clusterName=${this.clusterName() || 'mycluster0'} \\`,
      `  --set mesh.agent.cni=${this.cni()} \\`,
      `  --set mesh.spec.transport.tunnelInterface=${this.tunnelInterface() || 'orch-net0'} \\`,
      `  --set mesh.spec.transport.wireguardPort=${this.wireguardPort() || 51820} \\`,
      `  --set mesh.spec.routing.topology=${this.topology()} \\`,
      `  --set mesh.spec.routing.bgp.enabled=true \\`,
      `  --set mesh.spec.routing.bgp.engine=${this.bgpEngine()} \\`,
      `  --set mesh.spec.routing.bgp.port=${this.bgpPort() || 1790} \\`,
      `  --set mesh.spec.disconnectPolicy=${this.disconnectPolicy()} \\`,
      `  --set mesh.vip.enabled=true \\`,
      `  --set containerd.socketPath=/run/containerd/containerd.sock \\`,
      `  --set docker.mode=none \\`,
      `  --set persistence.enabled=${this.persistence()} \\`,
      `  --set community_mesh.enabled=${this.communityMesh()}`,
    ];
    return lines.join('\n');
  });

  readonly overviewPillars: FeatureCard[] = [
    {
      badge: '01',
      title: 'What Is Orchestra?',
      description:
        'A 100% safe Rust Kubernetes cluster orchestrator and independent multi-cluster mesh. It provisions multi-node kube-proxy-less clusters in Docker and links Cilium and Calico clusters seamlessly.',
    },
    {
      badge: '02',
      title: 'What Can It Do?',
      description:
        'Spin up v1.35–v1.37 clusters with automatic /16 subnet allocation, run in-kernel eBPF XDP/TC service routing, reconcile Mesh CRDs live, and export services across clusters as *.mesh.local.',
    },
    {
      badge: '03',
      title: 'Why It Exists',
      description:
        'Local tools stop at a single cluster and assume one CNI. Orchestra gives developers, platform teams, and network engineers realistic multi-cluster, multi-CNI behavior on one machine or in CI.',
    },
  ];

  readonly benefits: FeatureCard[] = [
    {
      badge: 'COST',
      title: 'Save Cloud Spend on Multi-Cluster Labs',
      description:
        'Test multi-cluster failover, service export/import, and CNI migrations locally or on one CI runner instead of paying for multiple managed cloud clusters.',
    },
    {
      badge: 'SPEED',
      title: 'Faster CI/CD & Safe Upgrade Testing',
      description:
        'Spin up isolated v1.35–v1.37 clusters with dynamic conflict-free /16 subnets to validate Helm charts, NetworkPolicies, and Kubernetes upgrades before touching production.',
    },
    {
      badge: 'FREEDOM',
      title: 'Zero Vendor Mesh Lock-In',
      description:
        'Connect Cilium and Calico clusters without forcing a single CNI across teams or rewriting workloads for Cilium Cluster Mesh or Calico native multi-cluster control planes.',
    },
    {
      badge: 'PERF',
      title: 'Lower Latency & No Sidecar Overhead',
      description:
        'Sidecarless node-level Mesh Agents and kube-proxy-less eBPF routing eliminate per-Pod proxy memory overhead and reduce packet processing cost.',
    },
    {
      badge: 'SAFETY',
      title: 'Non-Destructive Coexistence',
      description:
        'Dedicated Linux routing table 200, isolated /sys/fs/bpf/orchestra/mesh/ pins, pre-attach XDP/TC hook probes, and CIDR overlap rejection protect existing cluster networking.',
    },
    {
      badge: 'GOV',
      title: 'Security & Audit Readiness by Default',
      description:
        'Default-deny cross-cluster policies, least-privilege capabilities (no privileged: true), WireGuard key rotation, and structured audit events come built in.',
    },
  ];

  readonly features: FeatureCard[] = [
    {
      badge: 'RUST',
      title: '100% Safe Rust Control Plane',
      description:
        'Async Tokio + Tonic gRPC daemon with SQLite state persistence, operation journals, reconciliation checkpoints, and predictable low memory overhead.',
    },
    {
      badge: 'CNI',
      title: 'Heterogeneous Cilium & Calico',
      description:
        'Connect Cilium and Calico clusters independently without relying on Cilium Cluster Mesh or Calico native multi-cluster control planes.',
    },
    {
      badge: 'EBPF',
      title: 'Isolated eBPF & Hook Probe',
      description:
        'Pins strictly under /sys/fs/bpf/orchestra/mesh/ and inspects XDP/TC hooks before attaching so provider programs stay untouched.',
    },
    {
      badge: 'WG + BGP',
      title: 'Encrypted WireGuard & Native BGP',
      description:
        'Dedicated Linux routing table 200 and rule priority 200, zero-downtime peer key rotation, MTU & rp_filter preflight checks.',
    },
    {
      badge: 'CRD',
      title: 'Live Mesh CRD Reconciliation',
      description:
        'Reconciles mesh.orchestra.io/v1alpha1 resources, validates Pod CIDR overlaps, exports/imports services, and patches meshes/status.',
    },
    {
      badge: 'OBS',
      title: 'Prometheus Metrics & Audit Logs',
      description:
        'Built-in /metrics and /healthz HTTP server on :9090, structured audit events, and automatic ServiceMonitor CRD detection.',
    },
    {
      badge: 'SUBNET',
      title: 'Dynamic IPAM & Subnets',
      description:
        'Automatically picks the first conflict-free /16 block in 172.16–172.31 and rejects overlapping Pod or Service CIDRs before routing.',
    },
    {
      badge: 'SEC',
      title: 'Least-Privilege & Default-Deny',
      description:
        'Mesh Agent runs without privileged: true using only NET_ADMIN, BPF, PERFMON, and IPC_LOCK. Cross-cluster policies default to Deny.',
    },
    {
      badge: 'FED',
      title: 'Optional Community Mesh',
      description:
        'Built-in community_mesh module (disabled by default) federates existing Cilium Cluster Mesh or Calico/Tigera domains via VRF tables.',
    },
  ];

  readonly comparisonRows: ComparisonRow[] = [
    {
      capability: 'Primary Focus',
      orchestra: 'Multi-cluster + eBPF mesh orchestrator',
      kind: 'Single-cluster K8s in Docker (CI)',
      minikube: 'Local single-node dev VM/container',
      k3s: 'Lightweight production/edge K8s distro',
    },
    {
      capability: 'Multi-Cluster Native Mesh',
      orchestra: 'Yes (WireGuard + BGP + *.mesh.local)',
      kind: 'No (manual networking/external tools)',
      minikube: 'No (separate profiles only)',
      k3s: 'No (external mesh required)',
    },
    {
      capability: 'Heterogeneous CNI (Cilium ↔ Calico)',
      orchestra: 'Yes — first-class, sidecarless',
      kind: 'Single CNI per cluster (manual)',
      minikube: 'Single CNI flag per profile',
      k3s: 'Flannel default (manual swap)',
    },
    {
      capability: 'kube-proxy-less eBPF Dataplane',
      orchestra: 'Built-in XDP/TC + Cilium KPR',
      kind: 'Manual disable + CNI install',
      minikube: 'Manual config',
      k3s: 'Optional (--disable-kube-proxy)',
    },
    {
      capability: 'Control Plane Language & DB',
      orchestra: 'Rust (Tokio/Tonic) + SQLite journal',
      kind: 'Go CLI (ephemeral config)',
      minikube: 'Go CLI (local profile JSON)',
      k3s: 'Go binary + SQLite/etcd/dqlite',
    },
    {
      capability: 'Pod/Service CIDR Overlap Guard',
      orchestra: 'Automatic validation + rejection',
      kind: 'Manual',
      minikube: 'Manual',
      k3s: 'Manual',
    },
    {
      capability: 'Declarative Cluster + Mesh CRDs',
      orchestra: 'Yes (orchestra.io + mesh.orchestra.io)',
      kind: 'Cluster config YAML only',
      minikube: 'Flags / profiles',
      k3s: 'Server flags / config.yaml',
    },
    {
      capability: 'Least-Privilege Mesh Agent',
      orchestra: 'Yes (no privileged: true, hook probe)',
      kind: 'N/A',
      minikube: 'N/A',
      k3s: 'N/A',
    },
  ];

  readonly personas: PersonaGuide[] = [
    {
      id: 'developer',
      label: 'Developer',
      role: 'Cloud-Native Developer',
      goal: 'Spin up realistic Cilium or Calico clusters quickly and test multi-service apps locally.',
      whenToUse: 'Use YAML manifests for reproducible local clusters checked into your app repository, or Helm to attach an existing cluster to a shared mesh.',
      manifestFile: 'dev-cluster.yaml',
      manifestSnippet: `apiVersion: orchestra.io/v1alpha1
kind: Cluster
metadata:
  name: dev-cluster
spec:
  kubernetes_version: v1.37.1
  nodes:
    control_plane:
      count: 1
      image: orchestra-node:1.37.1
    workers:
      count: 2
      image: orchestra-node:1.37.1
  network:
    cni: cilium
    service_proxy: none
    pod_cidr: 10.38.0.0/16
    service_cidr: 10.116.0.0/12
  ebpf:
    enabled: true

# Apply with:
# orchestra cluster create dev-cluster --config dev-cluster.yaml`,
      helmSnippet: `helm repo add orchestra https://msaeedb40.github.io/orchestra/
helm repo update

helm upgrade --install orchestra orchestra/orchestra \\
  -n orchestra-system --create-namespace \\
  --set mesh.agent.clusterName=dev-cluster \\
  --set mesh.agent.cni=cilium \\
  --set persistence.enabled=false`,
      tips: [
        'Use orchestra node exec -it dev-cluster-worker-0 -- sh to debug directly inside a node.',
        'Keep persistence.enabled=false for ephemeral dev setups that you recreate frequently.',
      ],
    },
    {
      id: 'platform',
      label: 'Platform Eng',
      role: 'Platform / DevOps Engineer',
      goal: 'Standardize heterogeneous Cilium and Calico clusters with declarative Mesh topology and reusable Helm releases.',
      whenToUse: 'Deploy the agent with the reusable Helm chart (one chart for every cluster) and drive topology, exports, and imports through a single Mesh CR manifest.',
      manifestFile: 'mymesh.yaml',
      manifestSnippet: `apiVersion: mesh.orchestra.io/v1alpha1
kind: Mesh
metadata:
  name: orchestra-mesh
  namespace: orchestra-system
spec:
  enabled: true
  transport:
    enabled: true
    type: WireGuard
    wireguardPort: 51820
    tunnelInterface: orch-net0
  routing:
    mode: FullMesh
    topology: gateway
    bgp:
      enabled: true
      engine: native-bgpd
      localASN: 64512
      peerASN: 64513
      port: 1790
  disconnectPolicy: retain-last-known-good
  security:
    trustDomain: mesh.local
    mutualTLS: true
    encryption: true
  clusters:
    - name: mycluster0
      cni: cilium
      endpoint:
        address: 172.24.0.2
        port: 51820
      networking:
        podCIDR: [10.38.0.0/16]
        serviceCIDR: 10.116.0.0/12
    - name: mycluster6
      cni: calico
      endpoint:
        address: 172.25.0.2
        port: 51820
      networking:
        podCIDR: [10.40.0.0/16]
        serviceCIDR: 10.98.0.0/12

# Apply with:
# kubectl apply -f mymesh.yaml`,
      helmSnippet: `# Cluster A (Cilium)
helm upgrade --install orchestra orchestra/orchestra \\
  -n orchestra-system --create-namespace \\
  -f ./deployments/kubernetes/mesh-values.yaml \\
  --set mesh.agent.clusterName=mycluster0 \\
  --set mesh.agent.cni=cilium

# Cluster B (Calico)
helm upgrade --install orchestra orchestra/orchestra \\
  -n orchestra-system --create-namespace \\
  -f ./deployments/kubernetes/mesh-values.yaml \\
  --set mesh.agent.clusterName=mycluster6 \\
  --set mesh.agent.cni=calico`,
      tips: [
        'Use ./scripts/load-images.sh --cluster <name> to import local images into containerd k8s.io.',
        'Helm auto-skips ServiceMonitor if monitoring.coreos.com/v1 CRDs are absent.',
      ],
    },
    {
      id: 'netsec',
      label: 'Net / Sec',
      role: 'Networking & Security Engineer',
      goal: 'Enforce isolated eBPF pins, table 200 routing, WireGuard encryption, default-deny policies, and optional federation.',
      whenToUse: 'Use the Mesh CR to declare explicit service exports/imports and strict Pod CIDR boundaries, and toggle community_mesh in Helm only when federating vendor meshes.',
      manifestFile: 'secure-mesh.yaml',
      manifestSnippet: `apiVersion: mesh.orchestra.io/v1alpha1
kind: Mesh
metadata:
  name: secure-mesh
  namespace: orchestra-system
spec:
  enabled: true
  security:
    trustDomain: mesh.local
    mutualTLS: true
    encryption: true
  clusters:
    - name: prod-cilium
      cni: cilium
      endpoint:
        address: 172.24.0.2
        port: 51820
      networking:
        podCIDR: [10.38.0.0/16]
        serviceCIDR: 10.116.0.0/12
      services:
        export:
          - { namespace: orchestra-system, name: prod-api }
        import:
          - { namespace: orchestra-system, name: partner-api }

# Non-exported services are denied by default.`,
      helmSnippet: `# Optional federation for existing Cilium Cluster Mesh / Calico domains
helm upgrade --install orchestra orchestra/orchestra \\
  -n orchestra-system --create-namespace \\
  --set mesh.agent.clusterName=prod-cilium \\
  --set mesh.agent.cni=cilium \\
  --set community_mesh.enabled=true \\
  --set community_mesh.vrfTable=300 \\
  --set community_mesh.gateway.enabled=true \\
  --set community_mesh.gateway.wireguard.port=51821`,
      tips: [
        'Orchestra pins strictly under /sys/fs/bpf/orchestra/mesh/ and never detaches Cilium/Calico hooks.',
        'All traffic uses Linux table 200 and rule priority 200 to avoid colliding with Cilium fwmark rules.',
      ],
    },
    {
      id: 'sre',
      label: 'SRE / CI',
      role: 'SRE & CI/CD Engineer',
      goal: 'Validate charts, monitor mesh health on :9090/metrics, and run clean teardown/rollback workflows.',
      whenToUse: 'Use ci/test-values.yaml in automated pipelines for fast lint/template checks, and query /metrics, /healthz, and meshes/status in monitoring.',
      manifestFile: 'ci-check.sh',
      manifestSnippet: `# Validate Mesh CRD & inspect live status
kubectl apply -f ./mymesh.yaml
kubectl get mesh orchestra-mesh -n orchestra-system -o yaml

# Check Prometheus metrics & health directly from the agent
kubectl exec -n orchestra-system ds/orchestra-mesh-agent -- \\
  curl -sf http://127.0.0.1:9090/healthz
kubectl exec -n orchestra-system ds/orchestra-mesh-agent -- \\
  curl -sf http://127.0.0.1:9090/metrics | grep orchestra_mesh_`,
      helmSnippet: `# Fast CI lint + template check (no PVC required)
helm lint --strict ./deployments/kubernetes/orchestra \\
  -f ./deployments/kubernetes/orchestra/ci/test-values.yaml

helm template orchestra ./deployments/kubernetes/orchestra \\
  -n orchestra-system \\
  -f ./deployments/kubernetes/orchestra/ci/test-values.yaml

# Clean uninstall (preserves Cilium/Calico BPF paths)
helm uninstall orchestra -n orchestra-system`,
      tips: [
        'Monitor orchestra_mesh_reconcile_errors_total and orchestra_mesh_reconcile_duration_ms.',
        'Setting spec.enabled: false withdraws Orchestra-owned routes and tunnels cleanly.',
      ],
    },
  ];

  readonly cliGroups: Record<'mesh' | 'cluster' | 'ebpf', CliCommand[]> = {
    mesh: [
      { cmd: 'orchestra mesh enable', desc: 'Enable Orchestra Mesh control plane' },
      { cmd: 'orchestra mesh init', desc: 'Initialize mesh state and trust domain' },
      { cmd: 'orchestra mesh join <cluster>', desc: 'Join a Cilium or Calico cluster' },
      { cmd: 'orchestra mesh leave <cluster>', desc: 'Remove a cluster (aliases: deJoin, dejoin)' },
      { cmd: 'orchestra mesh status', desc: 'Inspect clusters, tunnels, and routes' },
      { cmd: 'orchestra mesh services list', desc: 'List exported *.mesh.local services' },
      { cmd: 'orchestra mesh routes list', desc: 'List cross-cluster table 200 routes' },
      { cmd: 'orchestra mesh connectivity status', desc: 'Inspect WireGuard peer connectivity' },
    ],
    cluster: [
      {
        cmd: 'orchestra cluster create mycluster0 --control-plane 1 --workers 2 --cni cilium',
        desc: 'Provision a kube-proxy-less Cilium cluster',
      },
      {
        cmd: 'orchestra cluster create mycluster6 --control-plane 1 --workers 1 --cni calico --pod-cidr 10.40.0.0/16',
        desc: 'Provision a Calico cluster with custom Pod CIDR',
      },
      { cmd: 'orchestra cluster list', desc: 'List managed Kubernetes clusters' },
      { cmd: 'orchestra node exec -it mycluster0-worker-0 -- sh', desc: 'Open a shell inside a node container' },
    ],
    ebpf: [
      { cmd: 'orchestra ebpf status', desc: 'Inspect Orchestra eBPF dataplane status' },
      { cmd: 'orchestra ebpf programs', desc: 'List registered eBPF programs & owners' },
      { cmd: 'orchestra system diagnostics', desc: 'Audit cgroups, networks, and bpffs mounts' },
    ],
  };

  readonly releaseHighlights = [
    'Engine-agnostic BgpEngine trait supporting native Rust bgpd & isolated FRR (/run/orchestra/mesh/frr)',
    'Default BGP port 1790 in Helm, values.yaml, and templates — prevents Calico port 179 collisions',
    'Pinned CNI version matrix (Cilium 1.14–1.17, Calico 3.26–3.29) & dual-stack WireGuard MTU/recursion guards',
    'Phase 15 orchestra-system cross-CNI reachability (MeshVIP 10.201.0.50/51, DNS failover, nftables)',
    'Multi-region WireGuard LAN/Internet UDP TX/RX, BGP Established & 4-region geo-mesh test suite (61/61 passing)',
    'NodeIdentity cascade revocation, CRL fingerprint tracking, audit logs, and optional --with-frr image build',
  ];

  async copyText(text: string, key: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(text);
      this.copiedKey.set(key);
      setTimeout(() => {
        if (this.copiedKey() === key) {
          this.copiedKey.set(null);
        }
      }, 1800);
    } catch {
      this.copiedKey.set(null);
    }
  }
}
