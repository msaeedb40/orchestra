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

    /// Selects a healthy endpoint using deterministic weighted round-robin,
    /// preferring `local_cluster` and failing over to remote clusters.
    pub fn select_weighted_endpoint<'a>(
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
            return self.pick_weighted(&local_healthy);
        }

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
        self.pick_weighted(&remote_healthy)
    }

    fn pick_weighted<'a>(&mut self, endpoints: &[&'a MeshEndpoint]) -> Option<&'a MeshEndpoint> {
        let total_weight: u64 = endpoints.iter().map(|ep| u64::from(ep.weight)).sum();
        if total_weight == 0 {
            let idx = self.round_robin_cursor % endpoints.len();
            self.round_robin_cursor = self.round_robin_cursor.wrapping_add(1);
            return Some(endpoints[idx]);
        }
        let mut slot = (self.round_robin_cursor as u64) % total_weight;
        self.round_robin_cursor = self.round_robin_cursor.wrapping_add(1);
        for ep in endpoints {
            let w = u64::from(ep.weight);
            if w == 0 {
                continue;
            }
            if slot < w {
                return Some(*ep);
            }
            slot -= w;
        }
        endpoints.last().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn test_weighted_endpoint_selection_respects_weights_and_local_preference() {
        let svc = GlobalService {
            name: "api".to_string(),
            namespace: "prod".to_string(),
            fqdn: "api.prod.mesh.local".to_string(),
            exported_by: HashSet::from(["cluster-a".to_string(), "cluster-b".to_string()]),
            endpoints: vec![
                MeshEndpoint {
                    cluster_name: "cluster-a".to_string(),
                    ip: IpAddr::V4(Ipv4Addr::new(10, 244, 1, 1)),
                    port: 8080,
                    protocol: "TCP".to_string(),
                    healthy: true,
                    weight: 3,
                },
                MeshEndpoint {
                    cluster_name: "cluster-a".to_string(),
                    ip: IpAddr::V4(Ipv4Addr::new(10, 244, 1, 2)),
                    port: 8080,
                    protocol: "TCP".to_string(),
                    healthy: true,
                    weight: 1,
                },
                MeshEndpoint {
                    cluster_name: "cluster-b".to_string(),
                    ip: IpAddr::V4(Ipv4Addr::new(10, 245, 1, 1)),
                    port: 8080,
                    protocol: "TCP".to_string(),
                    healthy: true,
                    weight: 10,
                },
            ],
        };

        let mut lb = LoadBalancer::new();
        let mut health = HealthManager::new();
        health.record_cluster_health("cluster-a", crate::health::HealthState::Healthy, 1);
        health.record_cluster_health("cluster-b", crate::health::HealthState::Healthy, 1);
        let mut count_a1 = 0;
        let mut count_a2 = 0;
        for _ in 0..8 {
            let ep = lb
                .select_weighted_endpoint(&svc, "cluster-a", &health)
                .unwrap();
            assert_eq!(ep.cluster_name, "cluster-a");
            if ep.ip == IpAddr::V4(Ipv4Addr::new(10, 244, 1, 1)) {
                count_a1 += 1;
            } else {
                count_a2 += 1;
            }
        }
        assert_eq!(count_a1, 6);
        assert_eq!(count_a2, 2);
    }
}
