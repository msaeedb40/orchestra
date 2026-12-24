import { ChangeDetectionStrategy, Component, input } from '@angular/core';

@Component({
  selector: 'app-empty-state',
  standalone: true,
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <section class="glass-card p-8 text-center flex flex-col items-center gap-2" role="status">
      <div class="text-sm font-semibold text-[var(--text-primary)]">{{ title() }}</div>
      <p class="text-sm text-[var(--text-secondary)] max-w-md">{{ description() }}</p>
    </section>
  `,
})
export class EmptyStateComponent {
  readonly title = input.required<string>();
  readonly description = input.required<string>();
}
