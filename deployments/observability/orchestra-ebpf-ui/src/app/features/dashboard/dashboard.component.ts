import { ChangeDetectionStrategy, Component, OnInit, inject, signal } from '@angular/core';
import { ObservabilityApiService } from '../../services/http/observability-api.service';
import { OverviewMetrics } from '../../models/observability.models';
import { MetricCardComponent } from '../../shared/components/metric-card/metric-card.component';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

@Component({
  selector: 'app-dashboard',
  standalone: true,
  imports: [MetricCardComponent, StatusBadgeComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">Overview / Platform Health</p>
          <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">Orchestra Overview</h1>
        </div>
        <div class="flex items-center gap-2">
          <app-status-badge
            [status]="metrics().degraded ? 'degraded' : 'healthy'"
            [customLabel]="metrics().degraded ? 'Degraded — Awaiting Core' : 'All Systems Operational'"
          />
          <button type="button" class="btn-ghost" (click)="refresh()">Refresh</button>
        </div>
      </header>

      <!-- 8 Operational Metric Cards -->
      <section aria-label="Key infrastructure metrics" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        <app-metric-card label="Total Clusters" [value]="metrics().total_clusters" [source]="metrics().source" [freshness]="metrics().freshness" [status]="metrics().degraded ? 'degraded' : 'healthy'" />
        <app-metric-card label="Healthy Nodes" [value]="metrics().healthy_nodes" [source]="metrics().source" [freshness]="metrics().freshness" status="healthy" />
        <app-metric-card label="K8s Workloads" [value]="metrics().kubernetes_workloads" [source]="metrics().source" [freshness]="metrics().freshness" status="healthy" />
        <app-metric-card label="Active eBPF Programs" [value]="metrics().active_ebpf_programs" [source]="metrics().source" [freshness]="metrics().freshness" status="healthy" />
        <app-metric-card label="Active Connections" [value]="metrics().active_connections" unit="conns" [source]="metrics().source" [freshness]="metrics().freshness" status="healthy" />
        <app-metric-card label="Packets / Second" [value]="metrics().packets_per_sec" unit="pps" [source]="metrics().source" [freshness]="metrics().freshness" status="healthy" />
        <app-metric-card label="Network Throughput" [value]="metrics().throughput_bytes_per_sec" unit="B/s" [source]="metrics().source" [freshness]="metrics().freshness" status="healthy" />
        <app-metric-card label="Security Events" [value]="metrics().security_events" [source]="metrics().source" [freshness]="metrics().freshness" [status]="metrics().security_events > 0 ? 'warning' : 'healthy'" />
      </section>

      <!-- Main panels -->
      <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
        <section class="glass-card p-5 lg:col-span-2 flex flex-col gap-3">
          <div class="flex items-center justify-between">
            <h2 class="text-sm font-semibold m-0">Traffic &amp; Dataplane Activity</h2>
            <span class="text-xs text-[var(--text-secondary)]">CNI Discovery: orchestra-network-engine</span>
          </div>
          <div class="h-48 rounded-md border border-dashed border-[var(--border-dark)] bg-[var(--bg-secondary)] flex items-center justify-center text-sm text-[var(--text-secondary)] px-4 text-center">
            Apache ECharts time-series panel ready. Connect Prometheus or live Orchestra Core telemetry to populate historical series.
          </div>
        </section>

        <section class="glass-card p-5 flex flex-col gap-3">
          <h2 class="text-sm font-semibold m-0">Subsystem Ownership</h2>
          <ul class="space-y-2.5 text-sm list-none m-0 p-0">
            <li class="flex items-center justify-between border-b border-[var(--border-dark)] pb-2">
              <span class="text-[var(--text-secondary)]">Orchestra Core</span>
              <app-status-badge status="degraded" customLabel="Awaiting" />
            </li>
            <li class="flex items-center justify-between border-b border-[var(--border-dark)] pb-2">
              <span class="text-[var(--text-secondary)]">eBPF Manager</span>
              <app-status-badge status="healthy" customLabel="Core-owned" />
            </li>
            <li class="flex items-center justify-between border-b border-[var(--border-dark)] pb-2">
              <span class="text-[var(--text-secondary)]">Envoy Gateway</span>
              <app-status-badge status="healthy" customLabel="Configured" />
            </li>
            <li class="flex items-center justify-between">
              <span class="text-[var(--text-secondary)]">Grafana Dashboards</span>
              <app-status-badge status="unknown" customLabel="Optional" />
            </li>
          </ul>
        </section>
      </div>
    </div>
  `,
})
export class DashboardComponent implements OnInit {
  private readonly api = inject(ObservabilityApiService);

  protected readonly metrics = signal<OverviewMetrics>({
    source: 'initializing',
    freshness: 'loading',
    timestamp: new Date().toISOString(),
    degraded: true,
    total_clusters: 0,
    healthy_nodes: 0,
    kubernetes_workloads: 0,
    active_ebpf_programs: 0,
    active_connections: 0,
    packets_per_sec: 0,
    throughput_bytes_per_sec: 0,
    security_events: 0,
  });

  ngOnInit(): void {
    this.refresh();
  }

  refresh(): void {
    this.api.getOverview().subscribe((data) => this.metrics.set(data));
  }
}
