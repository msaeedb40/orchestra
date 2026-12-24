import { ChangeDetectionStrategy, Component, OnInit, inject, signal } from '@angular/core';
import { NodeSummary } from '../../models/observability.models';
import { ObservabilityApiService } from '../../services/http/observability-api.service';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state.component';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

@Component({
  selector: 'app-nodes',
  standalone: true,
  imports: [StatusBadgeComponent, EmptyStateComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">Infrastructure / Nodes</p>
          <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">Cluster Nodes</h1>
        </div>
        <button type="button" class="btn-ghost" (click)="refresh()">Refresh</button>
      </header>

      @if (nodes().length > 0) {
        <section class="glass-card overflow-x-auto">
          <table class="w-full text-left border-collapse text-sm">
            <thead>
              <tr class="border-b border-[var(--border-dark)] text-xs text-[var(--text-secondary)] uppercase">
                <th scope="col" class="p-3">Node</th>
                <th scope="col" class="p-3">Cluster</th>
                <th scope="col" class="p-3">Role</th>
                <th scope="col" class="p-3">Status</th>
                <th scope="col" class="p-3">CPU</th>
                <th scope="col" class="p-3">Memory</th>
                <th scope="col" class="p-3">eBPF Programs</th>
              </tr>
            </thead>
            <tbody>
              @for (n of nodes(); track n.id) {
                <tr class="border-b border-[var(--border-dark)]/60">
                  <td class="p-3 font-medium text-[var(--text-primary)]">{{ n.name }}</td>
                  <td class="p-3 mono-id text-[var(--text-secondary)]">{{ n.cluster_id }}</td>
                  <td class="p-3">{{ n.role }}</td>
                  <td class="p-3"><app-status-badge [status]="n.status" /></td>
                  <td class="p-3 tabular-nums">{{ n.cpu_percent }}%</td>
                  <td class="p-3 tabular-nums">{{ n.memory_percent }}%</td>
                  <td class="p-3 tabular-nums">{{ n.ebpf_programs_loaded }}</td>
                </tr>
              }
            </tbody>
          </table>
        </section>
      } @else {
        <app-empty-state
          title="No nodes reported yet"
          description="Connect orchestra-backend to Orchestra Core's NodeService to inspect control-plane and worker node health, utilization, and loaded eBPF programs."
        />
      }
    </div>
  `,
})
export class NodesComponent implements OnInit {
  private readonly api = inject(ObservabilityApiService);
  protected readonly nodes = signal<NodeSummary[]>([]);

  ngOnInit(): void {
    this.refresh();
  }

  refresh(): void {
    this.api.getNodes().subscribe((data) => this.nodes.set(data));
  }
}
