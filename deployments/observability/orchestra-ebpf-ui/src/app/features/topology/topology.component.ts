import { ChangeDetectionStrategy, Component, signal } from '@angular/core';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

@Component({
  selector: 'app-topology',
  standalone: true,
  imports: [StatusBadgeComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">Network / Topology</p>
          <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">Cluster &amp; Network Topology</h1>
        </div>
        <div class="flex items-center gap-2" role="group" aria-label="Topology rendering mode">
          <button
            type="button"
            [class]="mode() === '2d' ? 'btn-primary' : 'btn-ghost'"
            (click)="mode.set('2d')"
          >
            2D Graph (Primary)
          </button>
          <button
            type="button"
            [class]="mode() === '3d' ? 'btn-primary' : 'btn-ghost'"
            (click)="mode.set('3d')"
          >
            3D WebGL (Optional)
          </button>
        </div>
      </header>

      <section class="glass-card p-6 min-h-[420px] flex flex-col justify-between gap-4">
        <div class="flex items-center justify-between">
          <span class="text-sm font-semibold">
            {{ mode() === '2d' ? '2D Topology Graph (Cytoscape.js Fallback)' : '3D Network Mesh (Three.js Lazy Engine)' }}
          </span>
          <app-status-badge status="healthy" [customLabel]="mode() === '2d' ? 'Accessible 2D' : 'WebGL Optional'" />
        </div>

        <div class="flex-1 rounded-md border border-dashed border-[var(--border-dark)] bg-[var(--bg-secondary)] p-8 flex flex-col items-center justify-center text-center gap-2">
          <div class="text-sm font-medium text-[var(--text-primary)]">
            {{ mode() === '2d'
              ? 'ORCHESTRA MESH → cluster-01 (Cilium eBPF) → Nodes → eBPF → Pods'
              : '3D renderer lazy-loads only when WebGL is supported and reduced-motion is disabled.' }}
          </div>
          <p class="text-xs text-[var(--text-secondary)] max-w-lg m-0">
            All operational data remains fully accessible in 2D mode without requiring GPU/WebGL capabilities.
          </p>
        </div>
      </section>
    </div>
  `,
})
export class TopologyComponent {
  protected readonly mode = signal<'2d' | '3d'>('2d');
}
