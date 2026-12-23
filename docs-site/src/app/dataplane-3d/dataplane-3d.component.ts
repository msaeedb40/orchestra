import { Component, computed, signal } from '@angular/core';

export interface FlowLayer {
  id: string;
  label: string;
  owner: 'cni' | 'orchestra';
  detail: string;
  bpfPath?: string;
  accent: string;
}

export type FlowScenario = 'authorized' | 'denied' | 'failover';
export type ViewPreset = 'iso' | 'top' | 'side';

@Component({
  selector: 'app-dataplane-3d',
  templateUrl: './dataplane-3d.component.html',
  styleUrl: './dataplane-3d.component.css',
})
export class Dataplane3dComponent {
  readonly isPlaying = signal(true);
  readonly direction = signal<'both' | 'forward' | 'return'>('both');
  readonly speed = signal<'slow' | 'normal' | 'fast'>('normal');
  readonly scenario = signal<FlowScenario>('authorized');
  readonly viewPreset = signal<ViewPreset>('iso');

  readonly rotateX = signal(24);
  readonly rotateY = signal(-14);
  readonly zoom = signal(1);
  readonly activeLayer = signal<FlowLayer | null>(null);

  private dragging = false;
  private startX = 0;
  private startY = 0;
  private baseRotX = 24;
  private baseRotY = -14;

  readonly sceneTransform = computed(
    () =>
      `perspective(1400px) scale(${this.zoom()}) rotateX(${this.rotateX()}deg) rotateY(${this.rotateY()}deg)`,
  );

  readonly durationSec = computed(() => {
    switch (this.speed()) {
      case 'slow':
        return '4.8s';
      case 'fast':
        return '1.3s';
      default:
        return '2.5s';
    }
  });

  readonly showForward = computed(
    () => this.direction() === 'both' || this.direction() === 'forward',
  );
  readonly showReturn = computed(
    () =>
      this.scenario() !== 'denied' &&
      (this.direction() === 'both' || this.direction() === 'return'),
  );

  readonly scenarioSummary = computed(() => {
    switch (this.scenario()) {
      case 'denied':
        return {
          badge: 'DEFAULT DENY',
          text: 'Unexported service blocked at Orchestra policy gate — packet dropped before entering WireGuard tunnel.',
          tone: 'denied',
        };
      case 'failover':
        return {
          badge: 'HEALTH FAILOVER',
          text: 'Local endpoint unhealthy — *.mesh.local automatically shifts traffic to healthy Cluster B over orch-net0.',
          tone: 'failover',
        };
      default:
        return {
          badge: 'ENCRYPTED FLOW',
          text: 'Authorized bidirectional traffic encrypted via WireGuard UDP :51820 (MTU 1370) across table 200.',
          tone: 'ok',
        };
    }
  });

  readonly ciliumLayers: FlowLayer[] = [
    {
      id: 'a-pod',
      label: 'Pod A (App)',
      owner: 'cni',
      detail: 'Workload in Cluster A (10.38.1.x) resolving mycluster6-api.orchestra-system.mesh.local.',
      accent: '#38bdf8',
    },
    {
      id: 'a-cni',
      label: 'Cilium Local CNI',
      owner: 'cni',
      detail: 'Owns local Pod IPAM, NetworkPolicy & kube-proxy replacement. Untouched by Orchestra.',
      bpfPath: '/sys/fs/bpf/cilium/',
      accent: '#38bdf8',
    },
    {
      id: 'a-route',
      label: 'Linux Table 200',
      owner: 'orchestra',
      detail: 'Policy rule priority 200 directs 10.40.0.0/16 to orch-net0 without touching Cilium fwmark rules.',
      bpfPath: '/sys/fs/bpf/orchestra/mesh/',
      accent: '#818cf8',
    },
    {
      id: 'a-wg',
      label: 'WireGuard (orch-net0)',
      owner: 'orchestra',
      detail: 'ChaCha20-Poly1305 encryption on UDP :51820, AllowedIPs validated, zero-downtime key rotation.',
      accent: '#34d399',
    },
  ];

  readonly calicoLayers: FlowLayer[] = [
    {
      id: 'b-pod',
      label: 'Pod B (App)',
      owner: 'cni',
      detail: 'Healthy target workload in Cluster B (10.40.1.x) replying along the symmetric return path.',
      accent: '#34d399',
    },
    {
      id: 'b-cni',
      label: 'Calico Local CNI',
      owner: 'cni',
      detail: 'Owns local Pod networking, policy & native BGP sessions. Completely isolated from Orchestra.',
      bpfPath: '/sys/fs/bpf/calico/',
      accent: '#34d399',
    },
    {
      id: 'b-route',
      label: 'Linux Table 200',
      owner: 'orchestra',
      detail: 'Policy rule priority 200 routes return traffic for 10.38.0.0/16 back into orch-net0.',
      bpfPath: '/sys/fs/bpf/orchestra/mesh/',
      accent: '#818cf8',
    },
    {
      id: 'b-wg',
      label: 'WireGuard (orch-net0)',
      owner: 'orchestra',
      detail: 'Decrypts inbound tunnel packets & verifies AllowedIPs + peer handshake freshness.',
      accent: '#34d399',
    },
  ];

  applyPreset(preset: ViewPreset): void {
    this.viewPreset.set(preset);
    switch (preset) {
      case 'top':
        this.rotateX.set(44);
        this.rotateY.set(0);
        this.zoom.set(0.95);
        break;
      case 'side':
        this.rotateX.set(8);
        this.rotateY.set(-28);
        this.zoom.set(1.0);
        break;
      default:
        this.rotateX.set(24);
        this.rotateY.set(-14);
        this.zoom.set(1.0);
        break;
    }
  }

  onPointerDown(event: PointerEvent): void {
    this.dragging = true;
    this.startX = event.clientX;
    this.startY = event.clientY;
    this.baseRotX = this.rotateX();
    this.baseRotY = this.rotateY();
  }

  onPointerMove(event: PointerEvent): void {
    if (!this.dragging) return;
    const dx = event.clientX - this.startX;
    const dy = event.clientY - this.startY;
    this.rotateY.set(Math.max(-44, Math.min(44, this.baseRotY + dx * 0.25)));
    this.rotateX.set(Math.max(4, Math.min(50, this.baseRotX - dy * 0.22)));
  }

  onPointerUp(): void {
    this.dragging = false;
  }

  resetView(): void {
    this.applyPreset('iso');
  }

  onKeyDown(event: KeyboardEvent): void {
    const step = 4;
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      this.rotateY.set(Math.max(-44, this.rotateY() - step));
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      this.rotateY.set(Math.min(44, this.rotateY() + step));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      this.rotateX.set(Math.min(50, this.rotateX() + step));
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      this.rotateX.set(Math.max(4, this.rotateX() - step));
    }
  }

  selectLayer(layer: FlowLayer): void {
    this.activeLayer.set(this.activeLayer()?.id === layer.id ? null : layer);
  }
}
