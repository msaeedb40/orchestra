import { Injectable, signal } from '@angular/core';

export interface NotificationItem {
  id: string;
  severity: 'info' | 'warning' | 'critical';
  message: string;
  timestamp: string;
}

@Injectable({ providedIn: 'root' })
export class NotificationStore {
  readonly items = signal<NotificationItem[]>([]);

  push(severity: NotificationItem['severity'], message: string): void {
    const entry: NotificationItem = {
      id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      severity,
      message,
      timestamp: new Date().toISOString(),
    };
    this.items.update((list) => [entry, ...list].slice(0, 50));
  }

  dismiss(id: string): void {
    this.items.update((list) => list.filter((i) => i.id !== id));
  }
}
