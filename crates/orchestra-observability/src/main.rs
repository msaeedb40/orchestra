//! Orchestra Observability Engine (`orchestra-observe`).
//!
//! Integrates `crates/orchestra-observability` (`MetricsRegistry`, `DiagnosticReport`,
//! `init_tracing`) with `crates/orchestra-ebpf` (`ServiceDataplane` kernel telemetry)
//! and exposes Prometheus `/metrics`, `/diagnostics`, and `/healthz` endpoints.

use orchestra_ebpf::ServiceDataplane;
use orchestra_observability::{DiagnosticReport, LogFormat, MetricsRegistry, init_tracing};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{Level, info, warn};

const ORCHESTRA_BPF_ROOT: &str = "/sys/fs/bpf/orchestra/mesh";

fn count_dir_entries(path: &Path) -> i64 {
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().count() as i64)
        .unwrap_or(0)
}

fn collect_ebpf_telemetry(registry: &MetricsRegistry, dataplane: &ServiceDataplane) {
    let bpf_root = Path::new(ORCHESTRA_BPF_ROOT);
    let bpf_fs_ready = i64::from(bpf_root.exists());
    let pinned_programs = count_dir_entries(&bpf_root.join("programs"));
    let pinned_maps = count_dir_entries(&bpf_root.join("maps"));
    let pinned_links = count_dir_entries(&bpf_root.join("links"));

    let managed_programs = dataplane
        .programs()
        .read()
        .map(|p| p.list().len() as i64)
        .unwrap_or(0);
    let managed_services = dataplane.maps().service_count() as i64;
    let managed_backends = dataplane.maps().backend_count() as i64;

    registry.set_gauge("orchestra_ebpf_bpffs_ready", bpf_fs_ready);
    registry.set_gauge(
        "orchestra_ebpf_programs_count",
        pinned_programs + managed_programs,
    );
    registry.set_gauge("orchestra_ebpf_maps_count", pinned_maps + managed_services);
    registry.set_gauge("orchestra_ebpf_links_count", pinned_links);
    registry.set_gauge("orchestra_ebpf_services_count", managed_services);
    registry.set_gauge("orchestra_ebpf_backends_count", managed_backends);
    registry.inc_counter("orchestra_reconcile_runs_total", 1);
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let log_format = match std::env::var("ORCHESTRA_LOG_FORMAT")
        .unwrap_or_else(|_| "json".to_string())
        .to_ascii_lowercase()
        .as_str()
    {
        "text" | "pretty" => LogFormat::Pretty,
        _ => LogFormat::Json,
    };
    let _ = init_tracing(Level::INFO, log_format);

    let listen_addr = std::env::var("ORCHESTRA_OBSERVE_LISTEN_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:9102".to_string());
    let scrape_interval_secs: u64 = std::env::var("ORCHESTRA_OBSERVE_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10)
        .max(1);

    let registry = Arc::new(MetricsRegistry::new());
    let dataplane = Arc::new(ServiceDataplane::new());
    let started_at = Instant::now();

    // Perform an initial eBPF telemetry collection before binding.
    collect_ebpf_telemetry(&registry, &dataplane);

    let poll_registry = Arc::clone(&registry);
    let poll_dataplane = Arc::clone(&dataplane);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(scrape_interval_secs));
        loop {
            interval.tick().await;
            collect_ebpf_telemetry(&poll_registry, &poll_dataplane);
        }
    });

    let listener = TcpListener::bind(&listen_addr).await?;
    info!(
        addr = %listen_addr,
        interval_secs = scrape_interval_secs,
        bpf_root = ORCHESTRA_BPF_ROOT,
        "orchestra-observe engine listening"
    );

    loop {
        let (mut socket, _) = tokio::select! {
            res = listener.accept() => match res {
                Ok(pair) => pair,
                Err(e) => {
                    warn!(error = %e, "failed to accept connection");
                    continue;
                }
            },
            _ = tokio::signal::ctrl_c() => {
                info!("shutting down orchestra-observe");
                break;
            }
        };

        let registry = Arc::clone(&registry);
        let dataplane = Arc::clone(&dataplane);
        let uptime_seconds = started_at.elapsed().as_secs();

        tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let n = socket.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);

            let (status, content_type, body) = if req.starts_with("GET /metrics") {
                let mut body = registry.render_prometheus();
                body.push_str("# TYPE orchestra_observe_uptime_seconds gauge\n");
                body.push_str(&format!(
                    "orchestra_observe_uptime_seconds {uptime_seconds}\n"
                ));
                ("200 OK", "text/plain; version=0.0.4; charset=utf-8", body)
            } else if req.starts_with("GET /diagnostics") {
                let prog_count = dataplane
                    .programs()
                    .read()
                    .map(|p| p.list().len())
                    .unwrap_or(0);
                let mut report = DiagnosticReport::new(
                    registry.get_gauge("orchestra_clusters_active").max(0) as usize,
                    registry.get_gauge("orchestra_nodes_active").max(0) as usize,
                    prog_count,
                    vec![format!("bpffs_root={ORCHESTRA_BPF_ROOT}")],
                );
                report.uptime_seconds = uptime_seconds;
                let json = report.to_json().unwrap_or_else(|_| "{}".to_string());
                ("200 OK", "application/json", json)
            } else if req.starts_with("GET /healthz") {
                ("200 OK", "text/plain; charset=utf-8", "ok\n".to_string())
            } else {
                (
                    "404 Not Found",
                    "text/plain; charset=utf-8",
                    "not found\n".to_string(),
                )
            };

            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
        });
    }

    Ok(())
}
