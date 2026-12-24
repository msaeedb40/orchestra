use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::get,
};
use chrono::Utc;
use serde::Serialize;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::audit::AuditLog;
use crate::auth::Role;
use crate::config::BackendConfig;
use crate::integration::CoreAdapter;

#[derive(Clone)]
pub struct AppState {
    pub config: BackendConfig,
    pub adapter: CoreAdapter,
    pub audit: AuditLog,
    pub request_count: Arc<AtomicU64>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    timestamp: String,
}

#[derive(Serialize)]
struct ReadinessResponse {
    status: &'static str,
    core_adapter: String,
    prometheus: String,
    grafana: String,
    xsrf_header: String,
    degraded_mode: bool,
}

#[derive(Serialize)]
struct OverviewResponse {
    source: &'static str,
    freshness: &'static str,
    timestamp: String,
    degraded: bool,
    total_clusters: usize,
    healthy_nodes: u32,
    kubernetes_workloads: u32,
    active_ebpf_programs: usize,
    active_connections: u64,
    packets_per_sec: f64,
    throughput_bytes_per_sec: f64,
    security_events: u64,
}

#[derive(Serialize)]
struct RequestMetricsResponse {
    total_requests: u64,
    requests_per_sec: f64,
    avg_latency_ms: f64,
    p95_latency_ms: f64,
    p99_latency_ms: f64,
    http_error_rate: f64,
    failed_requests: u64,
    active_connections: u64,
    gateway_health: &'static str,
    backend_availability: &'static str,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(prometheus_metrics))
        .route("/api/v1/overview", get(get_overview))
        .route("/api/v1/clusters", get(get_clusters))
        .route("/api/v1/nodes", get(get_nodes))
        .route("/api/v1/ebpf/programs", get(get_ebpf_programs))
        .route("/api/v1/ebpf/maps", get(get_ebpf_maps))
        .route("/api/v1/dataplane", get(get_dataplane))
        .route("/api/v1/requests/metrics", get(get_request_metrics))
        .route("/api/v1/audit", get(get_audit_logs))
        .with_state(state)
}

async fn healthz() -> impl IntoResponse {
    Json(HealthResponse {
        status: "ok",
        service: "orchestra-backend",
        timestamp: Utc::now().to_rfc3339(),
    })
}

async fn readyz(State(state): State<AppState>) -> impl IntoResponse {
    // Graceful degradation: backend remains ready to serve status even if Prometheus/Grafana/Core are unreachable.
    Json(ReadinessResponse {
        status: "ready",
        core_adapter: format!("awaiting_connection ({})", state.adapter.core_grpc_addr),
        prometheus: state.config.prometheus_url.clone(),
        grafana: state.config.grafana_url.clone(),
        xsrf_header: state.config.xsrf_header_name.clone(),
        degraded_mode: true,
    })
}

async fn prometheus_metrics(State(state): State<AppState>) -> impl IntoResponse {
    let total = state.request_count.load(Ordering::Relaxed);
    let body = format!(
        "# HELP orchestra_backend_requests_total Total HTTP requests handled by orchestra-backend.\n\
         # TYPE orchestra_backend_requests_total counter\n\
         orchestra_backend_requests_total {}\n",
        total
    );
    (
        StatusCode::OK,
        [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
        body,
    )
}

async fn get_overview(State(state): State<AppState>) -> impl IntoResponse {
    state.request_count.fetch_add(1, Ordering::Relaxed);
    let clusters = state.adapter.discover_clusters();
    let programs = state.adapter.discover_ebpf_programs();
    let dataplane = state.adapter.discover_dataplane("cluster-01");
    let healthy_nodes: u32 = clusters.iter().map(|c| c.nodes_healthy).sum();
    let workloads: u32 = clusters.iter().map(|c| c.workloads_total).sum();

    Json(OverviewResponse {
        source: "orchestra-backend-adapter",
        freshness: "live",
        timestamp: Utc::now().to_rfc3339(),
        degraded: true,
        total_clusters: clusters.len(),
        healthy_nodes,
        kubernetes_workloads: workloads,
        active_ebpf_programs: programs.len(),
        active_connections: dataplane.active_connections,
        packets_per_sec: dataplane.packets_per_sec,
        throughput_bytes_per_sec: dataplane.throughput_bytes_per_sec,
        security_events: 0,
    })
}

async fn get_clusters(State(state): State<AppState>) -> impl IntoResponse {
    state.request_count.fetch_add(1, Ordering::Relaxed);
    Json(state.adapter.discover_clusters())
}

async fn get_nodes(State(state): State<AppState>) -> impl IntoResponse {
    state.request_count.fetch_add(1, Ordering::Relaxed);
    Json(state.adapter.discover_nodes())
}

async fn get_ebpf_programs(State(state): State<AppState>) -> impl IntoResponse {
    state.request_count.fetch_add(1, Ordering::Relaxed);
    Json(state.adapter.discover_ebpf_programs())
}

async fn get_ebpf_maps(State(state): State<AppState>) -> impl IntoResponse {
    state.request_count.fetch_add(1, Ordering::Relaxed);
    Json(state.adapter.discover_ebpf_maps())
}

async fn get_dataplane(State(state): State<AppState>) -> impl IntoResponse {
    state.request_count.fetch_add(1, Ordering::Relaxed);
    Json(state.adapter.discover_dataplane("cluster-01"))
}

async fn get_request_metrics(State(state): State<AppState>) -> impl IntoResponse {
    let total = state.request_count.fetch_add(1, Ordering::Relaxed) + 1;
    Json(RequestMetricsResponse {
        total_requests: total,
        requests_per_sec: 0.0,
        avg_latency_ms: 0.0,
        p95_latency_ms: 0.0,
        p99_latency_ms: 0.0,
        http_error_rate: 0.0,
        failed_requests: 0,
        active_connections: 1,
        gateway_health: "healthy",
        backend_availability: "healthy",
    })
}

async fn get_audit_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    state.request_count.fetch_add(1, Ordering::Relaxed);
    let role_hdr = headers.get("x-orchestra-role").and_then(|v| v.to_str().ok());
    let role = Role::from_header(role_hdr);
    if !role.can_read_audit() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": "forbidden",
                "message": "Audit log access requires security_auditor, security_admin, or super_admin role."
            })),
        );
    }

    let logs = state.audit.recent(100).await;
    (
        StatusCode::OK,
        Json(serde_json::json!({ "role": role.as_str(), "entries": logs })),
    )
}
