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
    Leaving,
    Removed,
}

impl std::fmt::Display for ClusterMeshStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Joining => write!(f, "joining"),
            Self::Connected => write!(f, "connected"),
            Self::Degraded => write!(f, "degraded"),
            Self::Disconnected => write!(f, "disconnected"),
            Self::Leaving => write!(f, "leaving"),
            Self::Removed => write!(f, "removed"),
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
    heartbeats: HashMap<String, DateTime<Utc>>,
    locations: HashMap<String, String>,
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
        self.heartbeats.remove(cluster_name);
        self.locations.remove(cluster_name);
        self.clusters
            .remove(cluster_name)
            .ok_or_else(|| MeshError::ClusterNotFound(cluster_name.to_string()))
    }

    /// Records location metadata (region/zone/cloud/datacenter) for a registered cluster.
    pub fn set_location(
        &mut self,
        cluster_name: &str,
        location: impl Into<String>,
    ) -> Result<(), MeshError> {
        if !self.clusters.contains_key(cluster_name) {
            return Err(MeshError::ClusterNotFound(cluster_name.to_string()));
        }
        self.locations
            .insert(cluster_name.to_string(), location.into());
        Ok(())
    }

    /// Returns the recorded location metadata for `cluster_name`, if any.
    pub fn location(&self, cluster_name: &str) -> Option<&str> {
        self.locations.get(cluster_name).map(|s| s.as_str())
    }

    /// Records a liveness heartbeat for a registered cluster at `timestamp`.
    pub fn record_heartbeat(
        &mut self,
        cluster_name: &str,
        timestamp: DateTime<Utc>,
    ) -> Result<(), MeshError> {
        let entry = self
            .clusters
            .get_mut(cluster_name)
            .ok_or_else(|| MeshError::ClusterNotFound(cluster_name.to_string()))?;
        self.heartbeats.insert(cluster_name.to_string(), timestamp);
        if matches!(
            entry.status,
            ClusterMeshStatus::Degraded | ClusterMeshStatus::Disconnected
        ) {
            entry.status = ClusterMeshStatus::Connected;
        }
        Ok(())
    }

    /// Returns the last recorded heartbeat timestamp for `cluster_name`.
    pub fn last_heartbeat(&self, cluster_name: &str) -> Option<DateTime<Utc>> {
        self.heartbeats.get(cluster_name).copied()
    }

    /// Marks clusters whose heartbeat is older than `ttl_secs` as `Degraded`.
    /// Returns the sorted list of cluster names transitioned to `Degraded`.
    pub fn expire_stale_clusters(&mut self, now: DateTime<Utc>, ttl_secs: i64) -> Vec<String> {
        let mut expired = Vec::new();
        for (name, entry) in &mut self.clusters {
            if entry.status != ClusterMeshStatus::Connected {
                continue;
            }
            if let Some(last) = self.heartbeats.get(name)
                && (now - *last).num_seconds() > ttl_secs
            {
                entry.status = ClusterMeshStatus::Degraded;
                expired.push(name.clone());
            }
        }
        expired.sort();
        expired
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use std::net::Ipv4Addr;

    #[test]
    fn test_heartbeat_expiry_and_recovery() {
        let mut reg = ClusterRegistry::new();
        let t0 = Utc::now();
        reg.register(MeshClusterEntry {
            name: "cluster-a".to_string(),
            cni: CniPlugin::Cilium,
            pod_cidr: "10.244.0.0/16".parse().unwrap(),
            service_cidr: "10.96.0.0/16".parse().unwrap(),
            gateway_ip: IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            gateway_port: 51820,
            status: ClusterMeshStatus::Connected,
            joined_at: t0,
        })
        .unwrap();

        reg.record_heartbeat("cluster-a", t0).unwrap();
        assert_eq!(reg.last_heartbeat("cluster-a"), Some(t0));

        // Within TTL -> still Connected.
        assert!(
            reg.expire_stale_clusters(t0 + Duration::seconds(20), 60)
                .is_empty()
        );
        assert_eq!(
            reg.get("cluster-a").unwrap().status,
            ClusterMeshStatus::Connected
        );

        // Past TTL -> marked Degraded.
        let expired = reg.expire_stale_clusters(t0 + Duration::seconds(90), 60);
        assert_eq!(expired, vec!["cluster-a".to_string()]);
        assert_eq!(
            reg.get("cluster-a").unwrap().status,
            ClusterMeshStatus::Degraded
        );

        // New heartbeat recovers status to Connected.
        reg.record_heartbeat("cluster-a", t0 + Duration::seconds(95))
            .unwrap();
        assert_eq!(
            reg.get("cluster-a").unwrap().status,
            ClusterMeshStatus::Connected
        );

        // Location metadata lifecycle (region/zone/cloud).
        reg.set_location("cluster-a", "eu-central-1").unwrap();
        assert_eq!(reg.location("cluster-a"), Some("eu-central-1"));
        reg.deregister("cluster-a").unwrap();
        assert_eq!(reg.location("cluster-a"), None);
    }
}
