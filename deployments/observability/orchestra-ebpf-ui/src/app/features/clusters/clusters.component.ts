import { ChangeDetectionStrategy, Component, OnInit, inject, signal } from '@angular/core';
import { ClusterSummary } from '../../models/observability.models';
import { ObservabilityApiService } from '../../services/http/observability-api.service';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state.component';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

@Component({
  selector: 'app-clusters',
  standalone: true,
  imports: [StatusBadgeComponent, EmptyStateComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">Infrastructure / Clusters</p>
          <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">Kubernetes Clusters</h1>
        </div>
        <button type="button" class="btn-ghost" (click)="refresh()">Refresh</button>
      </header>

      @if (clusters().length > 0) {
        <section class="glass-card overflow-x-auto">
          <table class="w-full text-left border-collapse text-sm">
            <thead>
              <tr class="border-b border-[var(--border-dark)] text-xs text-[var(--text-secondary)] uppercase">
                <th scope="col" class="p-3">Cluster</th>
                <th scope="col" class="p-3">Status</th>
                <th scope="col" class="p-3">Primary CNI</th>
                <th scope="col" class="p-3">Dataplane</th>
                <th scope="col" class="p-3">Discovery Owner</th>
                <th scope="col" class="p-3">Nodes</th>
                <th scope="col" class="p-3">Workloads</th>
              </tr>
            </thead>
            <tbody>
              @for (c of clusters(); track c.id) {
                <tr class="border-b border-[var(--border-dark)]/60">
                  <td class="p-3 font-medium text-[var(--text-primary)]">{{ c.name }}</td>
                  <td class="p-3"><app-status-badge [status]="c.status" /></td>
                  <td class="p-3 mono-id uppercase">{{ c.primary_cni }}</td>
                  <td class="p-3 mono-id">{{ c.dataplane }}</td>
                  <td class="p-3 text-[var(--text-secondary)]">{{ c.provider_discovery }}</td>
                  <td class="p-3 tabular-nums">{{ c.nodes_healthy }} / {{ c.nodes_total }}</td>
                  <td class="p-3 tabular-nums">{{ c.workloads_total }}</td>
                </tr>
              }
            </tbody>
          </table>
        </section>
      } @else {
        <app-empty-state
          title="No clusters discovered yet"
          description="Connect orchestra-backend to Orchestra Core's ClusterService to discover clusters and active CNI providers (Cilium / Calico)."
        />
      }
    </div>
  `,
})
export class ClustersComponent implements OnInit {
  private readonly api = inject(ObservabilityApiService);
  protected readonly clusters = signal<ClusterSummary[]>([]);

  ngOnInit(): void {
    this.refresh();
  }

  refresh(): void {
    this.api.getClusters().subscribe((data) => this.clusters.set(data));
  }
}
