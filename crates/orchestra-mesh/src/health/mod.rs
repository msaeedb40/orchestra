//! Health monitoring for mesh clusters, nodes, and service endpoints.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Health status of a mesh cluster or endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HealthState {
    Healthy,
    Degraded,
    Unhealthy,
    #[default]
    Unknown,
}

impl std::fmt::Display for HealthState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Healthy => write!(f, "healthy"),
            Self::Degraded => write!(f, "degraded"),
            Self::Unhealthy => write!(f, "unhealthy"),
            Self::Unknown => write!(f, "unknown"),
        }
    }
}

/// Recorded health probe result for a cluster.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClusterHealth {
    pub cluster_name: String,
    pub state: HealthState,
    pub latency_ms: u32,
    pub last_checked: DateTime<Utc>,
}

/// Tracks cluster and endpoint health across the mesh.
#[derive(Debug, Clone, Default)]
pub struct HealthManager {
    clusters: HashMap<String, ClusterHealth>,
}

impl HealthManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a health probe result for a cluster.
    pub fn record_cluster_health(
        &mut self,
        cluster_name: &str,
        state: HealthState,
        latency_ms: u32,
    ) {
        self.clusters.insert(
            cluster_name.to_string(),
            ClusterHealth {
                cluster_name: cluster_name.to_string(),
                state,
                latency_ms,
                last_checked: Utc::now(),
            },
        );
    }

    /// Maps WireGuard handshake age (seconds) to cluster health:
    /// - `<= 180s` => `Healthy`
    /// - `181..=300s` => `Degraded`
    /// - `> 300s` or `None` => `Unhealthy`
    pub fn record_wireguard_handshake(
        &mut self,
        cluster_name: &str,
        handshake_age_secs: Option<u64>,
        latency_ms: u32,
    ) -> HealthState {
        let state = match handshake_age_secs {
            Some(secs) if secs <= 180 => HealthState::Healthy,
            Some(secs) if secs <= 300 => HealthState::Degraded,
            _ => HealthState::Unhealthy,
        };
        self.record_cluster_health(cluster_name, state, latency_ms);
        state
    }

    /// Removes health state for a cluster leaving the mesh.
    pub fn remove_cluster(&mut self, cluster_name: &str) {
        self.clusters.remove(cluster_name);
    }

    /// Returns whether a cluster is currently routable (Healthy or Degraded).
    pub fn is_cluster_available(&self, cluster_name: &str) -> bool {
        self.clusters
            .get(cluster_name)
            .map(|h| matches!(h.state, HealthState::Healthy | HealthState::Degraded))
            .unwrap_or(false)
    }

    /// Returns the health record for a cluster.
    pub fn get_cluster_health(&self, cluster_name: &str) -> Option<&ClusterHealth> {
        self.clusters.get(cluster_name)
    }

    /// Aggregates cluster health counts for liveness/readiness probes.
    pub fn readiness_summary(&self) -> ReadinessSummary {
        let mut healthy = 0usize;
        let mut degraded = 0usize;
        let mut unhealthy = 0usize;
        for c in self.clusters.values() {
            match c.state {
                HealthState::Healthy => healthy += 1,
                HealthState::Degraded => degraded += 1,
                HealthState::Unhealthy | HealthState::Unknown => unhealthy += 1,
            }
        }
        ReadinessSummary {
            ready: unhealthy == 0,
            healthy_clusters: healthy,
            degraded_clusters: degraded,
            unhealthy_clusters: unhealthy,
        }
    }
}

/// Aggregated readiness state across tracked mesh clusters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessSummary {
    pub ready: bool,
    pub healthy_clusters: usize,
    pub degraded_clusters: usize,
    pub unhealthy_clusters: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_readiness_summary_and_wireguard_handshake_mapping() {
        let mut hm = HealthManager::new();
        assert!(hm.readiness_summary().ready);

        assert_eq!(
            hm.record_wireguard_handshake("cluster-a", Some(30), 2),
            HealthState::Healthy
        );
        assert_eq!(
            hm.record_wireguard_handshake("cluster-b", Some(240), 5),
            HealthState::Degraded
        );
        let s1 = hm.readiness_summary();
        assert!(s1.ready);
        assert_eq!(s1.healthy_clusters, 1);
        assert_eq!(s1.degraded_clusters, 1);

        assert_eq!(
            hm.record_wireguard_handshake("cluster-b", Some(600), 0),
            HealthState::Unhealthy
        );
        let s2 = hm.readiness_summary();
        assert!(!s2.ready);
        assert_eq!(s2.unhealthy_clusters, 1);
    }
}
