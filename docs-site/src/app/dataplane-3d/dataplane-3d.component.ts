import { Component, computed, signal } from '@angular/core';

export interface FlowLayer {
  id: string;
  label: string;
  owner: 'cni' | 'orchestra' | 'kernel';
  detail: string;
  accent: string;
}

@Component({
  selector: 'app-dataplane-3d',
  templateUrl: './dataplane-3d.component.html',
  styleUrl: './dataplane-3d.component.css',
})
export class Dataplane3dComponent {
  readonly isPlaying = signal(true);
  readonly direction = signal<'both' | 'forward' | 'return'>('both');
  readonly speed = signal<'slow' | 'normal' | 'fast'>('normal');
  readonly rotateX = signal(24);
  readonly rotateY = signal(-14);
  readonly activeLayer = signal<FlowLayer | null>(null);

  private dragging = false;
  private startX = 0;
  private startY = 0;
  private baseRotX = 24;
  private baseRotY = -14;

  readonly sceneTransform = computed(
    () => `perspective(1200px) rotateX(${this.rotateX()}deg) rotateY(${this.rotateY()}deg)`,
  );

  readonly durationSec = computed(() => {
    switch (this.speed()) {
      case 'slow':
        return '4.8s';
      case 'fast':
        return '1.4s';
      default:
        return '2.6s';
    }
  });

  readonly showForward = computed(() => this.direction() === 'both' || this.direction() === 'forward');
  readonly showReturn = computed(() => this.direction() === 'both' || this.direction() === 'return');

  readonly ciliumLayers: FlowLayer[] = [
    {
      id: 'a-pod',
      label: 'Pod A (App)',
      owner: 'cni',
      detail: 'Workload in Cluster A (10.38.1.x) sending traffic to service.namespace.mesh.local.',
      accent: '#38bdf8',
    },
    {
      id: 'a-cni',
      label: 'Cilium Local CNI',
      owner: 'cni',
      detail: 'Owns local Pod IPAM, NetworkPolicy & /sys/fs/bpf/cilium/. Untouched by Orchestra.',
      accent: '#38bdf8',
    },
    {
      id: 'a-route',
      label: 'Linux Table 200',
      owner: 'orchestra',
      detail: 'Policy rule priority 200 routes remote CIDR 10.40.0.0/16 to orch-net0.',
      accent: '#818cf8',
    },
    {
      id: 'a-wg',
      label: 'WireGuard (orch-net0)',
      owner: 'orchestra',
      detail: 'Encrypts packets on UDP :51820 with MTU 1370 and zero-downtime key rotation.',
      accent: '#34d399',
    },
  ];

  readonly calicoLayers: FlowLayer[] = [
    {
      id: 'b-pod',
      label: 'Pod B (App)',
      owner: 'cni',
      detail: 'Target workload in Cluster B (10.40.1.x) responding over the symmetric return path.',
      accent: '#34d399',
    },
    {
      id: 'b-cni',
      label: 'Calico Local CNI',
      owner: 'cni',
      detail: 'Owns local Pod networking, policy & /sys/fs/bpf/calico/. Native BGP isolated.',
      accent: '#34d399',
    },
    {
      id: 'b-route',
      label: 'Linux Table 200',
      owner: 'orchestra',
      detail: 'Policy rule priority 200 directs return traffic for 10.38.0.0/16 into orch-net0.',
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
    this.rotateY.set(Math.max(-42, Math.min(42, this.baseRotY + dx * 0.25)));
    this.rotateX.set(Math.max(4, Math.min(48, this.baseRotX - dy * 0.22)));
  }

  onPointerUp(): void {
    this.dragging = false;
  }

  resetView(): void {
    this.rotateX.set(24);
    this.rotateY.set(-14);
  }

  onKeyDown(event: KeyboardEvent): void {
    const step = 4;
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      this.rotateY.set(Math.max(-42, this.rotateY() - step));
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      this.rotateY.set(Math.min(42, this.rotateY() + step));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      this.rotateX.set(Math.min(48, this.rotateX() + step));
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      this.rotateX.set(Math.max(4, this.rotateX() - step));
    }
  }

  selectLayer(layer: FlowLayer): void {
    this.activeLayer.set(this.activeLayer()?.id === layer.id ? null : layer);
  }
}
