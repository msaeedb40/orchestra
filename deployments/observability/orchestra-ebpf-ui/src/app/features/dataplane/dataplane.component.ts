import { ChangeDetectionStrategy, Component, OnInit, inject, signal } from '@angular/core';
import { DataplaneInfo } from '../../models/observability.models';
import { ObservabilityApiService } from '../../services/http/observability-api.service';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state.component';
import { MetricCardComponent } from '../../shared/components/metric-card/metric-card.component';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

@Component({
  selector: 'app-dataplane',
  standalone: true,
  imports: [MetricCardComponent, StatusBadgeComponent, EmptyStateComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">Network / Dataplane</p>
          <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">CNI &amp; eBPF Dataplane</h1>
        </div>
        <button type="button" class="btn-ghost" (click)="refresh()">Refresh</button>
      </header>

      @if (dataplane(); as dp) {
        <section class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
          <app-metric-card label="Primary CNI" [value]="dp.primary_cni.toUpperCase()" [source]="dp.discovered_by" [status]="dp.health" />
          <app-metric-card label="Dataplane Mode" [value]="dp.dataplane_mode" [source]="dp.discovered_by" [status]="dp.health" />
          <app-metric-card label="Packets / Second" [value]="dp.packets_per_sec" unit="pps" source="orchestra-backend" status="healthy" />
          <app-metric-card label="Active Connections" [value]="dp.active_connections" unit="conns" source="orchestra-backend" status="healthy" />
        </section>

        <section class="glass-card p-5 flex flex-col gap-3 text-sm">
          <div class="flex items-center justify-between">
            <h2 class="text-sm font-semibold m-0">Discovery Boundary</h2>
            <app-status-badge [status]="dp.health" [customLabel]="dp.health" />
          </div>
          <p class="text-[var(--text-secondary)] m-0">
            Cluster <span class="mono-id text-[var(--text-primary)]">{{ dp.cluster_id }}</span> reports kube-proxy replacement as
            <strong class="text-[var(--text-primary)]">{{ dp.kube_proxy_replacement ? 'enabled' : 'disabled' }}</strong>.
            Observability only reads CNI state from <span class="mono-id text-[var(--text-primary)]">{{ dp.discovered_by }}</span> and never modifies
            <span class="mono-id">/etc/cni/net.d/</span> or <span class="mono-id">/etc/calico-cni/net.d/</span>.
          </p>
        </section>
      } @else {
        <app-empty-state
          title="Dataplane status unavailable"
          description="Connect orchestra-backend to Orchestra Core's DataplaneService to inspect active Cilium/Calico eBPF dataplane status."
        />
      }
    </div>
  `,
})
export class DataplaneComponent implements OnInit {
  private readonly api = inject(ObservabilityApiService);
  protected readonly dataplane = signal<DataplaneInfo | null>(null);

  ngOnInit(): void {
    this.refresh();
  }

  refresh(): void {
    this.api.getDataplane().subscribe((data) => this.dataplane.set(data));
  }
}
