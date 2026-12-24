import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';
import { HealthStatus } from '../../../models/observability.models';

@Component({
  selector: 'app-status-badge',
  standalone: true,
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <span
      class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-medium border"
      [class]="badgeClasses()"
      [attr.aria-label]="'Status: ' + label()"
    >
      <span aria-hidden="true">{{ symbol() }}</span>
      <span>{{ label() }}</span>
    </span>
  `,
})
export class StatusBadgeComponent {
  readonly status = input<HealthStatus | string>('unknown');
  readonly customLabel = input<string | undefined>(undefined);

  protected readonly label = computed(() => this.customLabel() ?? this.status());

  protected readonly symbol = computed(() => {
    switch (this.status().toLowerCase()) {
      case 'healthy':
      case 'ok':
      case 'active':
        return '●';
      case 'degraded':
      case 'warning':
      case 'awaiting_connection':
        return '▲';
      case 'critical':
      case 'error':
      case 'unavailable':
        return '✕';
      default:
        return '○';
    }
  });

  protected readonly badgeClasses = computed(() => {
    switch (this.status().toLowerCase()) {
      case 'healthy':
      case 'ok':
      case 'active':
        return 'bg-[#22c55e]/15 text-[#4ade80] border-[#22c55e]/40';
      case 'degraded':
      case 'warning':
      case 'awaiting_connection':
        return 'bg-[#f59e0b]/15 text-[#fbbf24] border-[#f59e0b]/40';
      case 'critical':
      case 'error':
      case 'unavailable':
        return 'bg-[#ef4444]/15 text-[#f87171] border-[#ef4444]/40';
      default:
        return 'bg-[#94a3b8]/15 text-[#cbd5e1] border-[#263449]';
    }
  });
}
