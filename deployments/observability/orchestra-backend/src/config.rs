use std::env;
use std::net::SocketAddr;

#[derive(Debug, Clone)]
pub struct BackendConfig {
    pub http_addr: SocketAddr,
    pub grpc_addr: SocketAddr,
    pub core_grpc_addr: String,
    pub prometheus_url: String,
    pub grafana_url: String,
    pub reconnect_base_ms: u64,
    pub reconnect_max_ms: u64,
    #[allow(dead_code)]
    pub xsrf_cookie_name: String,
    pub xsrf_header_name: String,
    pub max_events_buffer: usize,
}

impl BackendConfig {
    pub fn from_env() -> Self {
        let http_addr = env::var("ORCHESTRA_BACKEND_HTTP_ADDR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| "0.0.0.0:8081".parse().expect("valid default http addr"));

        let grpc_addr = env::var("ORCHESTRA_BACKEND_GRPC_ADDR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| "0.0.0.0:50052".parse().expect("valid default grpc addr"));

        Self {
            http_addr,
            grpc_addr,
            core_grpc_addr: env::var("ORCHESTRA_CORE_GRPC_ADDR")
                .unwrap_or_else(|_| "http://127.0.0.1:50051".to_string()),
            prometheus_url: env::var("PROMETHEUS_URL")
                .unwrap_or_else(|_| "https://prometheus:9090".to_string()),
            grafana_url: env::var("GRAFANA_URL")
                .unwrap_or_else(|_| "http://grafana:3000".to_string()),
            reconnect_base_ms: env::var("ORCHESTRA_CORE_RECONNECT_BASE_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(500),
            reconnect_max_ms: env::var("ORCHESTRA_CORE_RECONNECT_MAX_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(30_000),
            xsrf_cookie_name: env::var("XSRF_COOKIE_NAME")
                .unwrap_or_else(|_| "XSRF-TOKEN".to_string()),
            xsrf_header_name: env::var("XSRF_HEADER_NAME")
                .unwrap_or_else(|_| "X-XSRF-TOKEN".to_string()),
            max_events_buffer: env::var("MAX_EVENTS_BUFFER")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1024),
        }
    }
}
