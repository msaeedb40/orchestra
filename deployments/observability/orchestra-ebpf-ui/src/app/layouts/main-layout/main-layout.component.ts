import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { RequestStore } from '../../state/requests/request.store';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

interface NavGroup {
  label: string;
  items: { label: string; path: string }[];
}

@Component({
  selector: 'app-main-layout',
  standalone: true,
  imports: [RouterOutlet, RouterLink, RouterLinkActive, StatusBadgeComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="min-h-screen flex flex-col">
      <!-- Topbar -->
      <header class="sticky top-0 z-30 h-14 border-b border-[var(--border-dark)] bg-[var(--bg-sidebar)]/95 backdrop-blur flex items-center justify-between px-4 gap-4">
        <div class="flex items-center gap-3">
          <button
            type="button"
            class="btn-ghost !px-2 !py-1 text-xs"
            (click)="sidebarOpen.update(v => !v)"
            [attr.aria-expanded]="sidebarOpen()"
            aria-label="Toggle navigation sidebar"
          >
            ☰
          </button>
          <a routerLink="/dashboard" class="flex items-center gap-2 no-underline">
            <span class="h-2.5 w-2.5 rounded-full bg-[var(--color-secondary)]"></span>
            <span class="font-semibold tracking-wide text-sm text-[var(--text-primary)]">ORCHESTRA</span>
            <span class="hidden sm:inline text-xs text-[var(--text-secondary)]">Observability</span>
          </a>
        </div>

        <div class="hidden md:flex items-center gap-2 flex-1 max-w-md">
          <label for="global-search" class="sr-only">Global search</label>
          <input
            id="global-search"
            type="search"
            placeholder="Search clusters, nodes, eBPF programs..."
            class="w-full rounded-md border border-[var(--border-dark)] bg-[var(--bg-secondary)] px-3 py-1.5 text-sm text-[var(--text-primary)] placeholder:text-[var(--text-secondary)]"
          />
        </div>

        <div class="flex items-center gap-3">
          <select
            aria-label="Cluster selector"
            class="rounded-md border border-[var(--border-dark)] bg-[var(--bg-secondary)] px-2.5 py-1.5 text-xs text-[var(--text-primary)]"
          >
            <option value="cluster-01">cluster-01 (Cilium eBPF)</option>
          </select>
          <app-status-badge
            [status]="requestStore.activeCount() > 0 ? 'degraded' : 'healthy'"
            [customLabel]="requestStore.activeCount() > 0 ? requestStore.activeCount() + ' active' : 'Gateway Ready'"
          />
        </div>
      </header>

      <!-- Body -->
      <div class="flex flex-1 min-h-0">
        @if (sidebarOpen()) {
          <nav
            aria-label="Primary navigation"
            class="w-60 shrink-0 border-r border-[var(--border-dark)] bg-[var(--bg-sidebar)] p-4 overflow-y-auto flex flex-col gap-5"
          >
            @for (group of navGroups; track group.label) {
              <div>
                <div class="px-2.5 mb-1.5 text-[11px] font-semibold tracking-wider text-[var(--text-secondary)]">
                  {{ group.label }}
                </div>
                <ul class="space-y-0.5 list-none m-0 p-0">
                  @for (item of group.items; track item.path) {
                    <li>
                      <a
                        [routerLink]="item.path"
                        routerLinkActive="bg-[var(--bg-elevated)] text-[var(--text-primary)] border-[var(--color-primary)]"
                        class="block rounded-md border-l-2 border-transparent px-2.5 py-1.5 text-sm text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-card)] no-underline transition-colors"
                      >
                        {{ item.label }}
                      </a>
                    </li>
                  }
                </ul>
              </div>
            }
          </nav>
        }

        <main id="main-content" class="flex-1 p-6 overflow-x-hidden" tabindex="-1">
          <router-outlet />
        </main>
      </div>
    </div>
  `,
})
export class MainLayoutComponent {
  protected readonly requestStore = inject(RequestStore);
  protected readonly sidebarOpen = signal(true);

  protected readonly navGroups: NavGroup[] = [
    {
      label: 'OVERVIEW',
      items: [{ label: 'Dashboard', path: '/dashboard' }],
    },
    {
      label: 'INFRASTRUCTURE',
      items: [
        { label: 'Clusters', path: '/clusters' },
        { label: 'Nodes', path: '/nodes' },
        { label: 'Kubernetes', path: '/kubernetes' },
      ],
    },
    {
      label: 'NETWORK',
      items: [
        { label: 'eBPF Explorer', path: '/ebpf' },
        { label: 'Topology (2D / 3D)', path: '/topology' },
        { label: 'Dataplane', path: '/dataplane' },
        { label: 'Flows', path: '/flows' },
      ],
    },
    {
      label: 'OBSERVABILITY',
      items: [
        { label: 'Metrics & Tracing', path: '/observability' },
        { label: 'Events', path: '/events' },
        { label: 'Diagnostics', path: '/diagnostics' },
        { label: 'Requests', path: '/requests' },
      ],
    },
    {
      label: 'SECURITY',
      items: [
        { label: 'Policies', path: '/security' },
        { label: 'Alerts', path: '/alerts' },
      ],
    },
    {
      label: 'SETTINGS',
      items: [{ label: 'Configuration', path: '/settings' }],
    },
  ];
}
