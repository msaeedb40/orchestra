use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Adapter boundary to Orchestra Core.
/// Read-only discovery only; never attaches eBPF programs, modifies maps, touches /etc/cni/net.d/ or /etc/calico-cni/net.d/.
#[derive(Debug, Clone)]
pub struct CoreAdapter {
    pub core_grpc_addr: String,
    #[allow(dead_code)]
    pub reconnect_base: Duration,
    #[allow(dead_code)]
    pub reconnect_max: Duration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterSummary {
    pub id: String,
    pub name: String,
    pub status: String,
    pub primary_cni: String,
    pub dataplane: String,
    pub provider_discovery: String,
    pub nodes_total: u32,
    pub nodes_healthy: u32,
    pub workloads_total: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeSummary {
    pub id: String,
    pub cluster_id: String,
    pub name: String,
    pub role: String,
    pub status: String,
    pub cpu_percent: f64,
    pub memory_percent: f64,
    pub ebpf_programs_loaded: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EbpfProgramSummary {
    pub id: String,
    pub name: String,
    pub program_type: String,
    pub attach_point: String,
    pub node_id: String,
    pub status: String,
    pub owner: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EbpfMapSummary {
    pub id: String,
    pub name: String,
    pub map_type: String,
    pub max_entries: u32,
    pub current_entries: u32,
    pub node_id: String,
    pub owner: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataplaneInfo {
    pub cluster_id: String,
    pub primary_cni: String,
    pub dataplane_mode: String,
    pub kube_proxy_replacement: bool,
    pub discovered_by: String,
    pub health: String,
    pub packets_per_sec: f64,
    pub throughput_bytes_per_sec: f64,
    pub active_connections: u64,
}

impl CoreAdapter {
    pub fn new(core_grpc_addr: String, reconnect_base_ms: u64, reconnect_max_ms: u64) -> Self {
        Self {
            core_grpc_addr,
            reconnect_base: Duration::from_millis(reconnect_base_ms.max(100)),
            reconnect_max: Duration::from_millis(reconnect_max_ms.max(1_000)),
        }
    }

    /// Computes capped exponential backoff for Core reconnection attempts.
    #[allow(dead_code)]
    pub fn backoff_delay(&self, attempt: u32) -> Duration {
        let factor = 1u64.checked_shl(attempt.min(10)).unwrap_or(1024);
        let candidate = self.reconnect_base.saturating_mul(factor as u32);
        candidate.min(self.reconnect_max)
    }

    pub fn discover_clusters(&self) -> Vec<ClusterSummary> {
        vec![ClusterSummary {
            id: "cluster-01".to_string(),
            name: "cluster-01".to_string(),
            status: "degraded".to_string(),
            primary_cni: "cilium".to_string(),
            dataplane: "ebpf".to_string(),
            provider_discovery: "orchestra-network-engine".to_string(),
            nodes_total: 0,
            nodes_healthy: 0,
            workloads_total: 0,
        }]
    }

    pub fn discover_nodes(&self) -> Vec<NodeSummary> {
        Vec::new()
    }

    pub fn discover_ebpf_programs(&self) -> Vec<EbpfProgramSummary> {
        Vec::new()
    }

    pub fn discover_ebpf_maps(&self) -> Vec<EbpfMapSummary> {
        Vec::new()
    }

    pub fn discover_dataplane(&self, cluster_id: &str) -> DataplaneInfo {
        DataplaneInfo {
            cluster_id: cluster_id.to_string(),
            primary_cni: "cilium".to_string(),
            dataplane_mode: "ebpf".to_string(),
            kube_proxy_replacement: true,
            discovered_by: "orchestra-network-engine".to_string(),
            health: "awaiting_core".to_string(),
            packets_per_sec: 0.0,
            throughput_bytes_per_sec: 0.0,
            active_connections: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_is_bounded() {
        let adapter = CoreAdapter::new("http://127.0.0.1:50051".into(), 500, 5_000);
        assert_eq!(adapter.backoff_delay(0), Duration::from_millis(500));
        assert_eq!(adapter.backoff_delay(1), Duration::from_millis(1_000));
        assert_eq!(adapter.backoff_delay(10), Duration::from_millis(5_000));
    }

    #[test]
    fn read_only_boundary_has_no_kernel_or_cni_writes() {
        let forbidden = [
            "/etc/cni/net.d",
            "/etc/calico-cni/net.d",
            "/sys/fs/bpf",
            "bpf_attach",
            "bpf_load",
            "libbpf",
            "std::fs::write",
            "std::fs::remove",
            "std::fs::create_dir",
            "std::fs::rename",
        ];

        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let cargo_toml = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap();
        for token in ["aya", "libbpf", "orchestra-ebpf"] {
            assert!(
                !cargo_toml.contains(token),
                "Cargo.toml must not depend on kernel/eBPF crate `{token}`"
            );
        }

        let src_dir = manifest_dir.join("src");
        for entry in std::fs::read_dir(&src_dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let content = std::fs::read_to_string(&path).unwrap();
            for (idx, line) in content.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed == "#[cfg(test)]" {
                    break;
                }
                if trimmed.starts_with("//") {
                    continue;
                }
                for pattern in forbidden {
                    assert!(
                        !trimmed.contains(pattern),
                        "Forbidden token `{pattern}` found in {}:{}: {trimmed}",
                        path.display(),
                        idx + 1
                    );
                }
            }
        }
    }
}
