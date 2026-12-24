import { ChangeDetectionStrategy, Component, OnInit, computed, inject, signal } from '@angular/core';
import { RequestMetrics } from '../../models/observability.models';
import { ObservabilityApiService } from '../../services/http/observability-api.service';
import { RequestStore } from '../../state/requests/request.store';
import { MetricCardComponent } from '../../shared/components/metric-card/metric-card.component';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

type HistoryFilter = 'all' | 'pending' | 'failed';

@Component({
  selector: 'app-requests-overview',
  standalone: true,
  imports: [MetricCardComponent, StatusBadgeComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">Observability / Request Management</p>
          <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">Request Monitoring</h1>
        </div>
        <div class="flex items-center gap-2">
          <app-status-badge
            [status]="backendMetrics().gateway_health"
            [customLabel]="'Gateway: ' + backendMetrics().gateway_health"
          />
          <app-status-badge
            [status]="backendMetrics().backend_availability"
            [customLabel]="'Backend: ' + backendMetrics().backend_availability"
          />
          <button type="button" class="btn-ghost" (click)="refresh()">Refresh</button>
        </div>
      </header>

      <!-- Live Backend / Gateway Metrics (/api/v1/requests/metrics) -->
      <section aria-label="Gateway and backend request metrics" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        <app-metric-card
          label="Total Backend Requests"
          [value]="backendMetrics().total_requests"
          source="/api/v1/requests/metrics"
          [status]="backendMetrics().backend_availability"
        />
        <app-metric-card
          label="Requests / Sec"
          [value]="backendMetrics().requests_per_sec"
          unit="rps"
          source="/api/v1/requests/metrics"
          [status]="backendMetrics().backend_availability"
        />
        <app-metric-card
          label="P95 / P99 Latency"
          [value]="backendMetrics().p95_latency_ms + ' / ' + backendMetrics().p99_latency_ms"
          unit="ms"
          source="/api/v1/requests/metrics"
          [status]="backendMetrics().backend_availability"
        />
        <app-metric-card
          label="HTTP Error Rate"
          [value]="backendMetrics().http_error_rate"
          unit="%"
          source="/api/v1/requests/metrics"
          [status]="backendMetrics().http_error_rate > 0 ? 'warning' : backendMetrics().backend_availability"
        />
      </section>

      <!-- Live Browser Interceptor Metrics (RequestStore) -->
      <section aria-label="Browser interceptor request metrics" class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4">
        <app-metric-card label="Recorded Client Calls" [value]="store.history().length" source="request-store" status="healthy" />
        <app-metric-card label="In-Flight" [value]="store.activeCount()" source="request-store" [status]="store.activeCount() > 0 ? 'degraded' : 'healthy'" />
        <app-metric-card label="Avg Client Latency" [value]="store.avgLatencyMs()" unit="ms" source="request-store" status="healthy" />
        <app-metric-card label="Failed Client Calls" [value]="store.failedCount()" source="request-store" [status]="store.failedCount() > 0 ? 'critical' : 'healthy'" />
      </section>

      <section class="glass-card overflow-x-auto">
        <div class="p-4 border-b border-[var(--border-dark)] flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 class="text-sm font-semibold m-0">Recent Request History</h2>
            <span class="text-xs text-[var(--text-secondary)]">Bounded buffer (last 200 intercepted requests)</span>
          </div>
          <div class="flex items-center gap-2" role="group" aria-label="Filter request history">
            <button type="button" [class]="filter() === 'all' ? 'btn-primary' : 'btn-ghost'" (click)="filter.set('all')">
              All ({{ store.history().length }})
            </button>
            <button type="button" [class]="filter() === 'pending' ? 'btn-primary' : 'btn-ghost'" (click)="filter.set('pending')">
              Pending ({{ store.activeCount() }})
            </button>
            <button type="button" [class]="filter() === 'failed' ? 'btn-primary' : 'btn-ghost'" (click)="filter.set('failed')">
              Failed ({{ store.failedCount() }})
            </button>
          </div>
        </div>
        <table class="w-full text-left border-collapse text-sm">
          <thead>
            <tr class="border-b border-[var(--border-dark)] text-xs text-[var(--text-secondary)] uppercase">
              <th scope="col" class="p-3">Request ID</th>
              <th scope="col" class="p-3">Method</th>
              <th scope="col" class="p-3">URL</th>
              <th scope="col" class="p-3">Status</th>
              <th scope="col" class="p-3">Duration</th>
              <th scope="col" class="p-3">Timestamp</th>
            </tr>
          </thead>
          <tbody>
            @for (req of filteredHistory(); track req.id) {
              <tr class="border-b border-[var(--border-dark)]/60">
                <td class="p-3 mono-id text-[var(--text-secondary)]">{{ req.id.slice(0, 12) }}</td>
                <td class="p-3 font-medium">{{ req.method }}</td>
                <td class="p-3 mono-id">{{ req.url }}</td>
                <td class="p-3">
                  <app-status-badge
                    [status]="req.status === 'error' || (typeof req.status === 'number' && req.status >= 400) ? 'critical' : req.status === 'pending' ? 'degraded' : 'healthy'"
                    [customLabel]="'' + req.status"
                  />
                </td>
                <td class="p-3 tabular-nums">{{ req.durationMs }} ms</td>
                <td class="p-3 tabular-nums text-xs text-[var(--text-secondary)]">{{ req.timestamp }}</td>
              </tr>
            } @empty {
              <tr>
                <td colspan="6" class="p-6 text-center text-[var(--text-secondary)]">
                  No matching requests recorded yet. Click Refresh to query /api/v1/requests/metrics.
                </td>
              </tr>
            }
          </tbody>
        </table>
      </section>
    </div>
  `,
})
export class RequestsOverviewComponent implements OnInit {
  private readonly api = inject(ObservabilityApiService);
  protected readonly store = inject(RequestStore);
  protected readonly filter = signal<HistoryFilter>('all');

  protected readonly backendMetrics = signal<RequestMetrics>({
    total_requests: 0,
    requests_per_sec: 0,
    avg_latency_ms: 0,
    p95_latency_ms: 0,
    p99_latency_ms: 0,
    http_error_rate: 0,
    failed_requests: 0,
    active_connections: 0,
    gateway_health: 'unknown',
    backend_availability: 'unknown',
  });

  protected readonly filteredHistory = computed(() => {
    const mode = this.filter();
    const list = this.store.history();
    if (mode === 'pending') {
      return list.filter((r) => r.status === 'pending');
    }
    if (mode === 'failed') {
      return list.filter((r) => r.status === 'error' || (typeof r.status === 'number' && r.status >= 400));
    }
    return list;
  });

  ngOnInit(): void {
    this.refresh();
  }

  refresh(): void {
    this.api.getRequestMetrics().subscribe((metrics) => this.backendMetrics.set(metrics));
  }
}
