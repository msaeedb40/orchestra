import { ChangeDetectionStrategy, Component } from '@angular/core';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state.component';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

@Component({
  selector: 'app-ebpf-explorer',
  standalone: true,
  imports: [EmptyStateComponent, StatusBadgeComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">Network / eBPF Explorer</p>
          <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">eBPF Programs &amp; Maps</h1>
        </div>
        <app-status-badge status="healthy" customLabel="Read-Only via Core Adapter" />
      </header>

      <div class="glass-card p-4 text-xs text-[var(--text-secondary)]">
        Ownership rule: Orchestra eBPF Manager is the sole owner of XDP/TC attachments and BPF maps.
        This UI consumes state exclusively through <span class="mono-id text-[var(--text-primary)]">orchestra-backend</span> gRPC-Web APIs.
      </div>

      <app-empty-state
        title="No eBPF programs reported yet"
        description="Connect orchestra-backend to Orchestra Core's EbpfService gRPC endpoint to inspect loaded programs, maps, attachments, and ring-buffer events."
      />
    </div>
  `,
})
export class EbpfExplorerComponent {}
