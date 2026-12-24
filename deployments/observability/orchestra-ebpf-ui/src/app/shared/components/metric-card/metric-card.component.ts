import { ChangeDetectionStrategy, Component, input } from '@angular/core';
import { StatusBadgeComponent } from '../status-badge/status-badge.component';

@Component({
  selector: 'app-metric-card',
  standalone: true,
  imports: [StatusBadgeComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <article class="glass-card p-4 flex flex-col gap-2">
      <div class="flex items-center justify-between gap-2">
        <span class="text-xs font-medium uppercase tracking-wider text-[var(--text-secondary)]">
          {{ label() }}
        </span>
        @if (status()) {
          <app-status-badge [status]="status()!" [customLabel]="freshness()" />
        }
      </div>
      <div class="flex items-baseline gap-2">
        <span class="text-2xl font-semibold text-[var(--text-primary)] tabular-nums">
          {{ value() }}
        </span>
        @if (unit()) {
          <span class="text-xs text-[var(--text-secondary)]">{{ unit() }}</span>
        }
      </div>
      <footer class="flex items-center justify-between text-[11px] text-[var(--text-secondary)] border-t border-[var(--border-dark)] pt-2">
        <span>Source: {{ source() }}</span>
        <span class="tabular-nums">{{ timestamp() }}</span>
      </footer>
    </article>
  `,
})
export class MetricCardComponent {
  readonly label = input.required<string>();
  readonly value = input.required<string | number>();
  readonly unit = input<string>('');
  readonly source = input<string>('orchestra-backend');
  readonly timestamp = input<string>('live');
  readonly freshness = input<string>('live');
  readonly status = input<string | undefined>('healthy');
}
