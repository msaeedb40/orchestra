import { ChangeDetectionStrategy, Component, OnInit, inject, signal } from '@angular/core';
import { AuditEntry } from '../../models/observability.models';
import { ObservabilityApiService } from '../../services/http/observability-api.service';
import { StatusBadgeComponent } from '../../shared/components/status-badge/status-badge.component';

@Component({
  selector: 'app-settings',
  standalone: true,
  imports: [StatusBadgeComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">Settings / Administration</p>
          <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">Configuration &amp; Audit</h1>
        </div>
        <button type="button" class="btn-ghost" (click)="refresh()">Refresh Audit Log</button>
      </header>

      <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <section class="glass-card p-5 flex flex-col gap-3">
          <h2 class="text-sm font-semibold m-0">RBAC Roles</h2>
          <ul class="space-y-2 text-sm list-none m-0 p-0">
            <li class="flex justify-between border-b border-[var(--border-dark)] pb-1.5"><span>Viewer</span><span class="text-[var(--text-secondary)]">Read-only dashboards</span></li>
            <li class="flex justify-between border-b border-[var(--border-dark)] pb-1.5"><span>Operator</span><span class="text-[var(--text-secondary)]">Approved operational actions</span></li>
            <li class="flex justify-between border-b border-[var(--border-dark)] pb-1.5"><span>Network Admin</span><span class="text-[var(--text-secondary)]">Network &amp; dataplane requests</span></li>
            <li class="flex justify-between border-b border-[var(--border-dark)] pb-1.5"><span>Security Admin</span><span class="text-[var(--text-secondary)]">Policies &amp; audit logs</span></li>
            <li class="flex justify-between border-b border-[var(--border-dark)] pb-1.5"><span>Security Auditor</span><span class="text-[var(--text-secondary)]">Read-only security &amp; audit</span></li>
            <li class="flex justify-between"><span>Cluster / Super Admin</span><span class="text-[var(--text-secondary)]">Full management via Core gRPC</span></li>
          </ul>
        </section>

        <section class="glass-card p-5 flex flex-col gap-3">
          <h2 class="text-sm font-semibold m-0">Gateway &amp; Security Posture</h2>
          <ul class="space-y-2.5 text-sm list-none m-0 p-0">
            <li class="flex items-center justify-between border-b border-[var(--border-dark)] pb-2">
              <span class="text-[var(--text-secondary)]">Ingress Controller</span>
              <app-status-badge status="healthy" customLabel="Gateway API v1.7.0" />
            </li>
            <li class="flex items-center justify-between border-b border-[var(--border-dark)] pb-2">
              <span class="text-[var(--text-secondary)]">TLS Termination</span>
              <app-status-badge status="healthy" customLabel="certificateRefs" />
            </li>
            <li class="flex items-center justify-between border-b border-[var(--border-dark)] pb-2">
              <span class="text-[var(--text-secondary)]">Browser Transport</span>
              <app-status-badge status="healthy" customLabel="gRPC-Web via Envoy" />
            </li>
            <li class="flex items-center justify-between">
              <span class="text-[var(--text-secondary)]">Kernel / CNI Access</span>
              <app-status-badge status="healthy" customLabel="Read-Only Core Adapter" />
            </li>
          </ul>
        </section>
      </div>

      <section class="glass-card overflow-x-auto">
        <div class="p-4 border-b border-[var(--border-dark)] flex items-center justify-between">
          <h2 class="text-sm font-semibold m-0">Recent Audit Entries</h2>
          <span class="text-xs text-[var(--text-secondary)]">Requires security_auditor, security_admin, or super_admin role</span>
        </div>
        <table class="w-full text-left border-collapse text-sm">
          <thead>
            <tr class="border-b border-[var(--border-dark)] text-xs text-[var(--text-secondary)] uppercase">
              <th scope="col" class="p-3">Time</th>
              <th scope="col" class="p-3">Actor</th>
              <th scope="col" class="p-3">Role</th>
              <th scope="col" class="p-3">Action</th>
              <th scope="col" class="p-3">Outcome</th>
            </tr>
          </thead>
          <tbody>
            @for (entry of auditEntries(); track entry.id) {
              <tr class="border-b border-[var(--border-dark)]/60">
                <td class="p-3 tabular-nums text-[var(--text-secondary)]">{{ entry.created_at }}</td>
                <td class="p-3 mono-id">{{ entry.actor_id }}</td>
                <td class="p-3">{{ entry.actor_role }}</td>
                <td class="p-3">{{ entry.action }}</td>
                <td class="p-3"><app-status-badge [status]="entry.outcome === 'ok' ? 'healthy' : 'warning'" [customLabel]="entry.outcome" /></td>
              </tr>
            } @empty {
              <tr>
                <td colspan="5" class="p-6 text-center text-[var(--text-secondary)]">No audit entries accessible for the current role.</td>
              </tr>
            }
          </tbody>
        </table>
      </section>
    </div>
  `,
})
export class SettingsComponent implements OnInit {
  private readonly api = inject(ObservabilityApiService);
  protected readonly auditEntries = signal<AuditEntry[]>([]);

  ngOnInit(): void {
    this.refresh();
  }

  refresh(): void {
    this.api.getAuditLogs().subscribe((entries) => this.auditEntries.set(entries));
  }
}
