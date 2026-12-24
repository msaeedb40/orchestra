import { Injectable, computed, signal } from '@angular/core';
import { RequestRecord } from '../../models/observability.models';

@Injectable({ providedIn: 'root' })
export class RequestStore {
  private readonly maxHistory = 200;
  readonly activeCount = signal<number>(0);
  readonly history = signal<RequestRecord[]>([]);

  readonly failedCount = computed(
    () => this.history().filter((r) => r.status === 'error' || (typeof r.status === 'number' && r.status >= 400)).length,
  );

  readonly avgLatencyMs = computed(() => {
    const completed = this.history().filter((r) => r.status !== 'pending');
    if (completed.length === 0) return 0;
    const sum = completed.reduce((acc, r) => acc + r.durationMs, 0);
    return Math.round(sum / completed.length);
  });

  start(record: Omit<RequestRecord, 'status' | 'durationMs'>): void {
    this.activeCount.update((c) => c + 1);
    const entry: RequestRecord = { ...record, status: 'pending', durationMs: 0 };
    this.history.update((list) => [entry, ...list].slice(0, this.maxHistory));
  }

  finish(id: string, status: number | 'error', durationMs: number, errorMessage?: string): void {
    this.activeCount.update((c) => Math.max(0, c - 1));
    this.history.update((list) =>
      list.map((item) => (item.id === id ? { ...item, status, durationMs, errorMessage } : item)),
    );
  }
}
