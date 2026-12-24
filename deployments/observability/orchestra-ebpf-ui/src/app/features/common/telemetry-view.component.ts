import { ChangeDetectionStrategy, Component, input } from '@angular/core';
import { EmptyStateComponent } from '../../shared/components/empty-state/empty-state.component';

@Component({
  selector: 'app-telemetry-view',
  standalone: true,
  imports: [EmptyStateComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="flex flex-col gap-6">
      <header>
        <p class="text-xs text-[var(--text-secondary)] uppercase tracking-wider m-0">{{ section() }}</p>
        <h1 class="text-2xl font-semibold text-[var(--text-primary)] m-0 mt-1">{{ title() }}</h1>
      </header>
      <app-empty-state [title]="'Awaiting live ' + title() + ' telemetry'" [description]="description()" />
    </div>
  `,
})
export class TelemetryViewComponent {
  readonly section = input<string>('Orchestra');
  readonly title = input<string>('Module');
  readonly description = input<string>('Connect live Orchestra Core, Prometheus, or Grafana endpoints to populate this view.');
}
