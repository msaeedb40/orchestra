//! Per-cluster Orchestra Mesh Agent.

use crate::data_plane::MeshDataPlane;
use crate::error::MeshError;
use crate::service_discovery::MeshEndpoint;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use tracing::info;

/// Runs inside each participating Kubernetes cluster to coordinate
/// local CNI endpoints with the Orchestra Mesh control plane.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshAgentConfig {
    pub cluster_name: String,
    pub cni: CniPlugin,
    pub tunnel_interface: String,
}

/// Per-cluster Mesh Agent instance.
#[derive(Debug, Clone)]
pub struct MeshAgent {
    pub config: MeshAgentConfig,
    pub dataplane: MeshDataPlane,
    pub running: bool,
}

impl MeshAgent {
    pub fn new(config: MeshAgentConfig) -> Self {
        Self {
            config,
            dataplane: MeshDataPlane::new(),
            running: false,
        }
    }

    /// Starts the mesh agent and attaches Orchestra's mesh eBPF hook.
    pub fn start(&mut self) -> Result<(), MeshError> {
        self.dataplane
            .attach_mesh_hook(&self.config.tunnel_interface)?;
        self.running = true;
        info!(
            cluster = %self.config.cluster_name,
            cni = ?self.config.cni,
            iface = %self.config.tunnel_interface,
            "Orchestra Mesh Agent started"
        );
        Ok(())
    }

    /// Stops the mesh agent and cleans up Orchestra-owned hooks.
    pub fn stop(&mut self) {
        self.dataplane.clear();
        self.running = false;
        info!(cluster = %self.config.cluster_name, "Orchestra Mesh Agent stopped");
    }

    /// Discovers local service endpoints from the cluster's CNI/kube-apiserver.
    pub fn build_local_endpoint(
        &self,
        ip: std::net::IpAddr,
        port: u16,
        protocol: &str,
    ) -> MeshEndpoint {
        MeshEndpoint {
            cluster_name: self.config.cluster_name.clone(),
            ip,
            port,
            protocol: protocol.to_string(),
            healthy: true,
            weight: 100,
        }
    }
}
