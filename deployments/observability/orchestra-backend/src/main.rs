mod audit;
mod auth;
mod config;
mod grpc;
mod http;
mod integration;

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use tonic::transport::Server;
use tracing::info;

use crate::audit::AuditLog;
use crate::config::BackendConfig;
use crate::grpc::BackendGrpcServices;
use crate::grpc::observability::v1::flow_service_server::FlowServiceServer;
use crate::grpc::observability::v1::metrics_service_server::MetricsServiceServer;
use crate::grpc::observability::v1::telemetry_service_server::TelemetryServiceServer;
use crate::grpc::orchestra::dataplane::v1::dataplane_service_server::DataplaneServiceServer;
use crate::grpc::orchestra::diagnostics::v1::diagnostics_service_server::DiagnosticsServiceServer;
use crate::grpc::orchestra::events::v1::event_service_server::EventServiceServer;
use crate::http::{AppState, build_router};
use crate::integration::CoreAdapter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "orchestra_backend=info,tower_http=info".into()),
        )
        .init();

    let cfg = BackendConfig::from_env();
    let adapter = CoreAdapter::new(
        cfg.core_grpc_addr.clone(),
        cfg.reconnect_base_ms,
        cfg.reconnect_max_ms,
    );
    let audit = AuditLog::new(cfg.max_events_buffer);
    audit
        .record(
            "startup",
            "system",
            "super_admin",
            "backend_start",
            "service",
            Some("orchestra-backend".to_string()),
            "ok",
        )
        .await;

    let http_state = AppState {
        config: cfg.clone(),
        adapter: adapter.clone(),
        audit,
        request_count: Arc::new(AtomicU64::new(0)),
    };

    let router = build_router(http_state);
    let listener = tokio::net::TcpListener::bind(cfg.http_addr).await?;
    let grpc_svc = BackendGrpcServices { adapter };

    info!(http = %cfg.http_addr, grpc = %cfg.grpc_addr, "Starting orchestra-backend");

    let http_server = axum::serve(listener, router);
    let grpc_server = Server::builder()
        .add_service(DataplaneServiceServer::new(grpc_svc.clone()))
        .add_service(DiagnosticsServiceServer::new(grpc_svc.clone()))
        .add_service(EventServiceServer::new(grpc_svc.clone()))
        .add_service(MetricsServiceServer::new(grpc_svc.clone()))
        .add_service(FlowServiceServer::new(grpc_svc.clone()))
        .add_service(TelemetryServiceServer::new(grpc_svc))
        .serve(cfg.grpc_addr);

    tokio::select! {
        res = http_server => { res?; }
        res = grpc_server => { res?; }
    }

    Ok(())
}
