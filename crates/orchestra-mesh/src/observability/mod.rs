//! Mesh observability: Prometheus metrics exposition and structured audit logging.

use std::sync::{Arc, RwLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{info, warn};

/// Snapshot of Orchestra Mesh operational metrics.
#[derive(Debug, Clone, Default)]
pub struct MeshMetricsSnapshot {
    pub connected_clusters: u64,
    pub active_tunnels: u64,
    pub established_bgp_sessions: u64,
    pub reconcile_total: u64,
    pub reconcile_errors_total: u64,
    pub last_reconcile_duration_ms: u64,
    pub policy_denies_total: u64,
    pub dns_queries_total: u64,
    pub frr_up: u64,
    pub frr_reloads_total: u64,
    pub bgp_status_json: String,
    pub wireguard_pubkey: String,
}

impl MeshMetricsSnapshot {
    /// Renders metrics in Prometheus text exposition format (`0.0.4`).
    pub fn render_prometheus(&self) -> String {
        format!(
            concat!(
                "# HELP orchestra_mesh_connected_clusters Number of connected mesh clusters.\n",
                "# TYPE orchestra_mesh_connected_clusters gauge\n",
                "orchestra_mesh_connected_clusters {}\n",
                "# HELP orchestra_mesh_active_tunnels Number of active WireGuard mesh tunnels.\n",
                "# TYPE orchestra_mesh_active_tunnels gauge\n",
                "orchestra_mesh_active_tunnels {}\n",
                "# HELP orchestra_mesh_bgp_sessions Number of established BGP sessions/routes.\n",
                "# TYPE orchestra_mesh_bgp_sessions gauge\n",
                "orchestra_mesh_bgp_sessions {}\n",
                "# HELP orchestra_mesh_reconcile_total Total reconciliation passes.\n",
                "# TYPE orchestra_mesh_reconcile_total counter\n",
                "orchestra_mesh_reconcile_total {}\n",
                "# HELP orchestra_mesh_reconcile_errors_total Total failed reconciliation passes.\n",
                "# TYPE orchestra_mesh_reconcile_errors_total counter\n",
                "orchestra_mesh_reconcile_errors_total {}\n",
                "# HELP orchestra_mesh_reconcile_duration_ms Last reconciliation duration in ms.\n",
                "# TYPE orchestra_mesh_reconcile_duration_ms gauge\n",
                "orchestra_mesh_reconcile_duration_ms {}\n",
                "# HELP orchestra_mesh_policy_denies_total Total cross-cluster policy denials.\n",
                "# TYPE orchestra_mesh_policy_denies_total counter\n",
                "orchestra_mesh_policy_denies_total {}\n",
                "# HELP orchestra_mesh_dns_queries_total Total mesh.local DNS queries handled.\n",
                "# TYPE orchestra_mesh_dns_queries_total counter\n",
                "orchestra_mesh_dns_queries_total {}\n",
                "# HELP orchestra_mesh_frr_up Whether isolated FRR bgpd is running (1=up, 0=down).\n",
                "# TYPE orchestra_mesh_frr_up gauge\n",
                "orchestra_mesh_frr_up {}\n",
                "# HELP orchestra_mesh_frr_reloads_total Total atomic FRR bgpd.conf reloads.\n",
                "# TYPE orchestra_mesh_frr_reloads_total counter\n",
                "orchestra_mesh_frr_reloads_total {}\n",
            ),
            self.connected_clusters,
            self.active_tunnels,
            self.established_bgp_sessions,
            self.reconcile_total,
            self.reconcile_errors_total,
            self.last_reconcile_duration_ms,
            self.policy_denies_total,
            self.dns_queries_total,
            self.frr_up,
            self.frr_reloads_total,
        )
    }
}

/// Thread-safe metrics handle shared between the reconcile loop and HTTP server.
#[derive(Debug, Clone, Default)]
pub struct MeshMetrics {
    inner: Arc<RwLock<MeshMetricsSnapshot>>,
}

impl MeshMetrics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_reconcile(
        &self,
        connected_clusters: usize,
        active_tunnels: usize,
        established_bgp_sessions: usize,
        duration_ms: u64,
    ) {
        if let Ok(mut g) = self.inner.write() {
            g.connected_clusters = connected_clusters as u64;
            g.active_tunnels = active_tunnels as u64;
            g.established_bgp_sessions = established_bgp_sessions as u64;
            g.reconcile_total += 1;
            g.last_reconcile_duration_ms = duration_ms;
        }
    }

    pub fn record_reconcile_error(&self) {
        if let Ok(mut g) = self.inner.write() {
            g.reconcile_total += 1;
            g.reconcile_errors_total += 1;
        }
    }

    pub fn record_policy_deny(&self) {
        if let Ok(mut g) = self.inner.write() {
            g.policy_denies_total += 1;
        }
    }

    pub fn record_dns_query(&self) {
        if let Ok(mut g) = self.inner.write() {
            g.dns_queries_total += 1;
        }
    }

    pub fn record_frr_state(&self, running: bool) {
        if let Ok(mut g) = self.inner.write() {
            g.frr_up = u64::from(running);
        }
    }

    pub fn record_frr_reload(&self) {
        if let Ok(mut g) = self.inner.write() {
            g.frr_reloads_total += 1;
        }
    }

    pub fn update_bgp_status(&self, json: String) {
        if let Ok(mut g) = self.inner.write() {
            g.bgp_status_json = json;
        }
    }

    pub fn update_wireguard_pubkey(&self, pubkey: String) {
        if let Ok(mut g) = self.inner.write() {
            g.wireguard_pubkey = pubkey;
        }
    }

    pub fn wireguard_pubkey(&self) -> Option<String> {
        self.inner
            .read()
            .ok()
            .map(|g| g.wireguard_pubkey.clone())
            .filter(|s| !s.is_empty())
    }

    pub fn bgp_status_json(&self) -> String {
        self.inner
            .read()
            .map(|g| {
                if g.bgp_status_json.is_empty() {
                    "{}\n".to_string()
                } else {
                    g.bgp_status_json.clone()
                }
            })
            .unwrap_or_else(|_| "{}\n".to_string())
    }

    pub fn render(&self) -> String {
        self.inner
            .read()
            .map(|g| g.render_prometheus())
            .unwrap_or_default()
    }
}

/// Serves `/metrics` over plain HTTP on `bind_addr` (e.g. `0.0.0.0:9090`).
pub async fn serve_metrics(bind_addr: &str, metrics: MeshMetrics) -> std::io::Result<()> {
    let listener = TcpListener::bind(bind_addr).await?;
    info!(addr = %bind_addr, "Orchestra Mesh metrics endpoint listening");

    loop {
        let (mut socket, _) = match listener.accept().await {
            Ok(pair) => pair,
            Err(e) => {
                warn!(error = %e, "Metrics accept error");
                continue;
            }
        };
        let metrics = metrics.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 512];
            let n = socket.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let (status, content_type, body) = if req.starts_with("GET /metrics") {
                (
                    "200 OK",
                    "text/plain; version=0.0.4; charset=utf-8",
                    metrics.render(),
                )
            } else if req.starts_with("GET /bgp") {
                (
                    "200 OK",
                    "application/json; charset=utf-8",
                    metrics.bgp_status_json(),
                )
            } else if req.starts_with("GET /wireguard/pubkey") {
                match metrics.wireguard_pubkey() {
                    Some(pk) => ("200 OK", "text/plain; charset=utf-8", format!("{pk}\n")),
                    None => (
                        "503 Service Unavailable",
                        "text/plain; charset=utf-8",
                        "wireguard key not initialized\n".to_string(),
                    ),
                }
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
}

/// Structured audit event for security-relevant mesh mutations.
pub fn emit_audit_event(action: &str, resource: &str, detail: &str) {
    info!(
        target: "orchestra_mesh::audit",
        action = %action,
        resource = %resource,
        detail = %detail,
        "mesh audit event"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prometheus_metrics_rendering() {
        let metrics = MeshMetrics::new();
        metrics.record_reconcile(2, 1, 2, 14);
        metrics.record_reconcile_error();

        let rendered = metrics.render();
        assert!(rendered.contains("orchestra_mesh_connected_clusters 2"));
        assert!(rendered.contains("orchestra_mesh_active_tunnels 1"));
        assert!(rendered.contains("orchestra_mesh_bgp_sessions 2"));
        assert!(rendered.contains("orchestra_mesh_reconcile_total 2"));
        assert!(rendered.contains("orchestra_mesh_reconcile_errors_total 1"));
        assert!(rendered.contains("orchestra_mesh_reconcile_duration_ms 14"));

        metrics.update_bgp_status(r#"{"enabled":true,"established_sessions":1}"#.to_string());
        assert!(
            metrics
                .bgp_status_json()
                .contains("\"established_sessions\":1")
        );

        assert!(metrics.wireguard_pubkey().is_none());
        metrics.update_wireguard_pubkey("qQgE27IyRw0I9+YKp7yH/aatlHjQlt27T2jOnRfEmHM=".to_string());
        assert_eq!(
            metrics.wireguard_pubkey().as_deref(),
            Some("qQgE27IyRw0I9+YKp7yH/aatlHjQlt27T2jOnRfEmHM=")
        );
    }
}
