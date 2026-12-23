//! Per-cluster Orchestra Mesh Agent.

use crate::data_plane::{MeshDataPlane, pins};
use crate::error::MeshError;
use crate::provider_adapters::{
    CniProviderAdapter, CompatibilityReport, detect_provider_with_adapter,
};
use crate::service_discovery::MeshEndpoint;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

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
    pub last_compatibility_report: Option<CompatibilityReport>,
    pub running: bool,
}

impl MeshAgent {
    pub fn new(config: MeshAgentConfig) -> Self {
        Self {
            config,
            dataplane: MeshDataPlane::new(),
            last_compatibility_report: None,
            running: false,
        }
    }

    /// Resolves the read-only CNI provider adapter configured for this agent.
    pub fn provider_adapter(&self) -> Result<Box<dyn CniProviderAdapter>, MeshError> {
        detect_provider_with_adapter(Some(self.config.cni)).ok_or_else(|| {
            MeshError::ProviderError(format!(
                "no provider adapter available for CNI {:?}",
                self.config.cni
            ))
        })
    }

    /// Runs read-only compatibility validation against the configured CNI provider.
    pub fn check_compatibility(&mut self) -> Result<CompatibilityReport, MeshError> {
        let adapter = self.provider_adapter()?;
        let report = adapter.validate_compatibility()?;
        self.last_compatibility_report = Some(report.clone());
        Ok(report)
    }

    /// Starts the mesh agent, validates CNI coexistence, and attaches Orchestra's mesh eBPF hook.
    pub fn start(&mut self) -> Result<(), MeshError> {
        let report = self.check_compatibility()?;
        if !report.compatible {
            warn!(
                cluster = %self.config.cluster_name,
                cni = ?self.config.cni,
                issues = report.issues.len(),
                "CNI compatibility check reported errors"
            );
            return Err(MeshError::ProviderError(format!(
                "cluster '{}' CNI {:?} failed compatibility check",
                self.config.cluster_name, self.config.cni
            )));
        }

        if let Err(e) = pins::ensure_mesh_pin_dirs() {
            warn!(
                cluster = %self.config.cluster_name,
                error = %e,
                "Could not initialize Orchestra BPF pin hierarchy; continuing without bpffs pins"
            );
        }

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
