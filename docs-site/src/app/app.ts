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

@Component({
  selector: 'app-root',
  imports: [FormsModule, Dataplane3dComponent],
  templateUrl: './app.html',
  styleUrl: './app.css',
})
export class App {
  readonly version = 'v1.2.1';
  readonly repoUrl = 'https://github.com/msaeedb40/orchestra';
  readonly helmRepoUrl = 'https://msaeedb40.github.io/orchestra/';

  // Interactive Helm command builder state
  readonly clusterName = signal('mycluster0');
  readonly namespace = signal('orchestra-system');
  readonly cni = signal<'cilium' | 'calico'>('cilium');
  readonly tunnelInterface = signal('orch-net0');
  readonly wireguardPort = signal(51820);
  readonly communityMesh = signal(false);
  readonly persistence = signal(false);

  readonly copiedKey = signal<string | null>(null);
  readonly activeTab = signal<'mesh' | 'cluster' | 'ebpf'>('mesh');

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
      `  --set persistence.enabled=${this.persistence()} \\`,
      `  --set community_mesh.enabled=${this.communityMesh()}`,
    ];
    return lines.join('\n');
  });

  readonly features: FeatureCard[] = [
    {
      badge: 'RUST',
      title: '100% Safe Rust Control Plane',
      description:
        'Async Tokio + Tonic gRPC daemon with SQLite state persistence, reconciliation journals, and predictable low memory overhead.',
    },
    {
      badge: 'CNI',
      title: 'Heterogeneous Cilium & Calico',
      description:
        'Connect Cilium and Calico clusters independently without relying on Cilium Cluster Mesh or Calico native mesh control planes.',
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
        'Built-in /metrics and /healthz HTTP server on :9090, structured audit events, and optional ServiceMonitor auto-detection.',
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
    'Live Mesh CRD (mesh.orchestra.io/v1alpha1) watcher & meshes/status patching',
    'Pre-attach XDP/TC hook probe protecting Cilium & Calico dataplanes',
    'Prometheus /metrics & /healthz server on :9090 with structured audit logging',
    'Optional community_mesh provider-mesh federation (disabled by default)',
    'NetworkBackend abstraction, WireGuard MTU/rp_filter preflight & zero-downtime key rotation',
    'Reusable Helm chart with ServiceMonitor CRD auto-detection on orchestra-pg',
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
