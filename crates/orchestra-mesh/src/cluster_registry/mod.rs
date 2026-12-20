//! Cluster registry for Orchestra Mesh participating clusters.

use crate::error::MeshError;
use chrono::{DateTime, Utc};
use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;

/// Operational status of a cluster in the mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ClusterMeshStatus {
    #[default]
    Joining,
    Connected,
    Degraded,
    Disconnected,
}

impl std::fmt::Display for ClusterMeshStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Joining => write!(f, "joining"),
            Self::Connected => write!(f, "connected"),
            Self::Degraded => write!(f, "degraded"),
            Self::Disconnected => write!(f, "disconnected"),
        }
    }
}

/// Metadata for a Kubernetes cluster registered in Orchestra Mesh.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshClusterEntry {
    pub name: String,
    pub cni: CniPlugin,
    pub pod_cidr: Ipv4Net,
    pub service_cidr: Ipv4Net,
    pub gateway_ip: IpAddr,
    pub gateway_port: u16,
    pub status: ClusterMeshStatus,
    pub joined_at: DateTime<Utc>,
}

/// Maintains the registry of participating clusters and their CNI/CIDR metadata.
#[derive(Debug, Clone, Default)]
pub struct ClusterRegistry {
    clusters: HashMap<String, MeshClusterEntry>,
}

impl ClusterRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a cluster in the mesh, rejecting duplicate names or overlapping Pod CIDRs.
    pub fn register(&mut self, entry: MeshClusterEntry) -> Result<(), MeshError> {
        if self.clusters.contains_key(&entry.name) {
            return Err(MeshError::ClusterAlreadyJoined(entry.name));
        }

        for existing in self.clusters.values() {
            if cidr_overlaps(existing.pod_cidr, entry.pod_cidr) {
                return Err(MeshError::CidrConflict {
                    cluster: entry.name,
                    reason: format!(
                        "pod CIDR {} overlaps with cluster '{}' ({})",
                        entry.pod_cidr, existing.name, existing.pod_cidr
                    ),
                });
            }
            if cidr_overlaps(existing.service_cidr, entry.service_cidr) {
                return Err(MeshError::CidrConflict {
                    cluster: entry.name,
                    reason: format!(
                        "service CIDR {} overlaps with cluster '{}' ({})",
                        entry.service_cidr, existing.name, existing.service_cidr
                    ),
                });
            }
        }

        self.clusters.insert(entry.name.clone(), entry);
        Ok(())
    }

    /// Removes a cluster from the mesh registry.
    pub fn deregister(&mut self, cluster_name: &str) -> Result<MeshClusterEntry, MeshError> {
        self.clusters
            .remove(cluster_name)
            .ok_or_else(|| MeshError::ClusterNotFound(cluster_name.to_string()))
    }

    /// Updates the status of a registered cluster.
    pub fn set_status(
        &mut self,
        cluster_name: &str,
        status: ClusterMeshStatus,
    ) -> Result<(), MeshError> {
        let entry = self
            .clusters
            .get_mut(cluster_name)
            .ok_or_else(|| MeshError::ClusterNotFound(cluster_name.to_string()))?;
        entry.status = status;
        Ok(())
    }

    /// Returns a cluster entry by name.
    pub fn get(&self, cluster_name: &str) -> Option<&MeshClusterEntry> {
        self.clusters.get(cluster_name)
    }

    /// Lists all registered clusters sorted by name.
    pub fn list(&self) -> Vec<&MeshClusterEntry> {
        let mut items: Vec<&MeshClusterEntry> = self.clusters.values().collect();
        items.sort_by(|a, b| a.name.cmp(&b.name));
        items
    }

    /// Number of registered clusters.
    pub fn len(&self) -> usize {
        self.clusters.len()
    }

    /// Returns true if no clusters are registered.
    pub fn is_empty(&self) -> bool {
        self.clusters.is_empty()
    }
}

fn cidr_overlaps(a: Ipv4Net, b: Ipv4Net) -> bool {
    a.contains(&b.network()) || b.contains(&a.network())
}
