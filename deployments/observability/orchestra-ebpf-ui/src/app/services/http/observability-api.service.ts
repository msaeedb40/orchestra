import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { Observable, catchError, map, of } from 'rxjs';
import {
  AuditEntry,
  ClusterSummary,
  DataplaneInfo,
  EbpfMapSummary,
  EbpfProgramSummary,
  NodeSummary,
  OverviewMetrics,
  RequestMetrics,
} from '../../models/observability.models';

@Injectable({ providedIn: 'root' })
export class ObservabilityApiService {
  private readonly http = inject(HttpClient);
  private readonly apiBase = '/api/v1';

  getOverview(): Observable<OverviewMetrics> {
    return this.http.get<OverviewMetrics>(`${this.apiBase}/overview`).pipe(
      catchError(() =>
        of({
          source: 'orchestra-backend (unreachable)',
          freshness: 'offline',
          timestamp: new Date().toISOString(),
          degraded: true,
          total_clusters: 0,
          healthy_nodes: 0,
          kubernetes_workloads: 0,
          active_ebpf_programs: 0,
          active_connections: 0,
          packets_per_sec: 0,
          throughput_bytes_per_sec: 0,
          security_events: 0,
        }),
      ),
    );
  }

  getClusters(): Observable<ClusterSummary[]> {
    return this.http.get<ClusterSummary[]>(`${this.apiBase}/clusters`).pipe(catchError(() => of([])));
  }

  getNodes(): Observable<NodeSummary[]> {
    return this.http.get<NodeSummary[]>(`${this.apiBase}/nodes`).pipe(catchError(() => of([])));
  }

  getEbpfPrograms(): Observable<EbpfProgramSummary[]> {
    return this.http.get<EbpfProgramSummary[]>(`${this.apiBase}/ebpf/programs`).pipe(catchError(() => of([])));
  }

  getEbpfMaps(): Observable<EbpfMapSummary[]> {
    return this.http.get<EbpfMapSummary[]>(`${this.apiBase}/ebpf/maps`).pipe(catchError(() => of([])));
  }

  getDataplane(): Observable<DataplaneInfo | null> {
    return this.http.get<DataplaneInfo>(`${this.apiBase}/dataplane`).pipe(catchError(() => of(null)));
  }

  getAuditLogs(): Observable<AuditEntry[]> {
    return this.http.get<{ entries: AuditEntry[] }>(`${this.apiBase}/audit`).pipe(
      map((res) => res.entries ?? []),
      catchError(() => of([])),
    );
  }

  getRequestMetrics(): Observable<RequestMetrics> {
    return this.http.get<RequestMetrics>(`${this.apiBase}/requests/metrics`).pipe(
      catchError(() =>
        of({
          total_requests: 0,
          requests_per_sec: 0,
          avg_latency_ms: 0,
          p95_latency_ms: 0,
          p99_latency_ms: 0,
          http_error_rate: 0,
          failed_requests: 0,
          active_connections: 0,
          gateway_health: 'unavailable',
          backend_availability: 'unavailable',
        }),
      ),
    );
  }
}
