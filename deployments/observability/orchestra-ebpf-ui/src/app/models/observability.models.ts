export type HealthStatus = 'healthy' | 'degraded' | 'critical' | 'unknown';

export interface OverviewMetrics {
  source: string;
  freshness: string;
  timestamp: string;
  degraded: boolean;
  total_clusters: number;
  healthy_nodes: number;
  kubernetes_workloads: number;
  active_ebpf_programs: number;
  active_connections: number;
  packets_per_sec: number;
  throughput_bytes_per_sec: number;
  security_events: number;
}

export interface ClusterSummary {
  id: string;
  name: string;
  status: string;
  primary_cni: 'cilium' | 'calico' | string;
  dataplane: string;
  provider_discovery: string;
  nodes_total: number;
  nodes_healthy: number;
  workloads_total: number;
}

export interface RequestMetrics {
  total_requests: number;
  requests_per_sec: number;
  avg_latency_ms: number;
  p95_latency_ms: number;
  p99_latency_ms: number;
  http_error_rate: number;
  failed_requests: number;
  active_connections: number;
  gateway_health: string;
  backend_availability: string;
}

export interface RequestRecord {
  id: string;
  method: string;
  url: string;
  status: number | 'pending' | 'error';
  durationMs: number;
  timestamp: string;
  errorMessage?: string;
}

export interface NodeSummary {
  id: string;
  cluster_id: string;
  name: string;
  role: string;
  status: string;
  cpu_percent: number;
  memory_percent: number;
  ebpf_programs_loaded: number;
}

export interface EbpfProgramSummary {
  id: string;
  name: string;
  program_type: string;
  attach_point: string;
  node_id: string;
  status: string;
  owner: string;
}

export interface EbpfMapSummary {
  id: string;
  name: string;
  map_type: string;
  max_entries: number;
  current_entries: number;
  node_id: string;
  owner: string;
}

export interface DataplaneInfo {
  cluster_id: string;
  primary_cni: string;
  dataplane_mode: string;
  kube_proxy_replacement: boolean;
  discovered_by: string;
  health: string;
  packets_per_sec: number;
  throughput_bytes_per_sec: number;
  active_connections: number;
}

export interface AuditEntry {
  id: string;
  request_id: string;
  actor_id: string;
  actor_role: string;
  action: string;
  resource_type: string;
  resource_id: string | null;
  outcome: string;
  created_at: string;
}
