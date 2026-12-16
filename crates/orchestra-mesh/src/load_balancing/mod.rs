//! Multi-cluster load balancing with local-cluster preference and failover.

use crate::health::HealthManager;
use crate::service_discovery::{GlobalService, MeshEndpoint};

/// Selects endpoints for global mesh services.
#[derive(Debug, Clone, Default)]
pub struct LoadBalancer {
    round_robin_cursor: usize,
}

impl LoadBalancer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Selects a healthy endpoint for `service`, preferring `local_cluster`
    /// and failing over to healthy remote clusters if local endpoints are unavailable.
    pub fn select_endpoint<'a>(
        &mut self,
        service: &'a GlobalService,
        local_cluster: &str,
        health: &HealthManager,
    ) -> Option<&'a MeshEndpoint> {
        let local_healthy: Vec<&MeshEndpoint> = service
            .endpoints
            .iter()
            .filter(|ep| {
                ep.healthy
                    && ep.cluster_name == local_cluster
                    && health.is_cluster_available(&ep.cluster_name)
            })
            .collect();

        if !local_healthy.is_empty() {
            let idx = self.round_robin_cursor % local_healthy.len();
            self.round_robin_cursor = self.round_robin_cursor.wrapping_add(1);
            return Some(local_healthy[idx]);
        }

        // Failover to healthy remote cluster endpoints.
        let remote_healthy: Vec<&MeshEndpoint> = service
            .endpoints
            .iter()
            .filter(|ep| {
                ep.healthy
                    && ep.cluster_name != local_cluster
                    && health.is_cluster_available(&ep.cluster_name)
            })
            .collect();

        if remote_healthy.is_empty() {
            return None;
        }

        let idx = self.round_robin_cursor % remote_healthy.len();
        self.round_robin_cursor = self.round_robin_cursor.wrapping_add(1);
        Some(remote_healthy[idx])
    }
}
