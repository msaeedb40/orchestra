//! Orchestra Mesh Control Plane coordinator.

use crate::cluster_registry::{ClusterMeshStatus, ClusterRegistry, MeshClusterEntry};
use crate::connectivity::{ConnectivityManager, ConnectivityStatus};
use crate::data_plane::MeshDataPlane;
use crate::error::MeshError;
use crate::health::{HealthManager, HealthState};
use crate::identity::IdentityManager;
use crate::load_balancing::LoadBalancer;
use crate::policy::PolicyManager;
use crate::reconciliation::{MeshReconciler, ReconciliationReport};
use crate::routing::MeshRoute;
use crate::routing::engine::BgpEngine;
use crate::routing::types::fsm::BgpEvent;
use crate::routing::types::messages::{BgpMessage, BgpUpdate};
use crate::service_discovery::{GlobalService, MeshEndpoint, ServiceDiscovery};
use crate::trust::TrustManager;
use crate::tunnel::TunnelManager;
use chrono::Utc;
use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use tracing::info;

/// Placement topology for BGP peers and WireGuard tunnel endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MeshTopologyMode {
    /// Selected gateway nodes terminate WireGuard tunnels and BGP sessions.
    #[default]
    Gateway,
    /// Eligible worker/networking nodes participate directly in peering.
    Distributed,
}

/// Data-plane failure policy when the Mesh Controller is temporarily unreachable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DisconnectPolicy {
    /// Keep last-known-good tunnels/routes up to `max_staleness_secs`.
    RetainLastKnownGood { max_staleness_secs: u64 },
    /// Withdraw remote routes if controller stays unreachable past `timeout_secs`.
    WithdrawOnTimeout { timeout_secs: u64 },
}

impl Default for DisconnectPolicy {
    fn default() -> Self {
        Self::RetainLastKnownGood {
            max_staleness_secs: 300,
        }
    }
}

impl DisconnectPolicy {
    /// Returns true if state last synced at `last_sync_epoch` is stale at `now_epoch`.
    pub fn is_stale(&self, last_sync_epoch: u64, now_epoch: u64) -> bool {
        let elapsed = now_epoch.saturating_sub(last_sync_epoch);
        match self {
            Self::RetainLastKnownGood { max_staleness_secs } => elapsed > *max_staleness_secs,
            Self::WithdrawOnTimeout { timeout_secs } => elapsed > *timeout_secs,
        }
    }

    /// Returns true if routes should be withdrawn once the threshold elapses.
    pub fn should_withdraw_on_stale(&self) -> bool {
        matches!(self, Self::WithdrawOnTimeout { .. })
    }
}

/// High-level mesh operational status.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshStatusSummary {
    pub enabled: bool,
    pub initialized: bool,
    pub cluster_count: usize,
    pub service_count: usize,
    pub tunnel_count: usize,
    pub route_count: usize,
    pub desired_state_version: u64,
    pub topology: MeshTopologyMode,
    pub disconnect_policy: DisconnectPolicy,
}

/// Central coordinator for Orchestra Mesh.
///
/// Owns cluster registry, service discovery, identity/trust, connectivity/tunnels,
/// cross-cluster routing, policy, health, and eBPF dataplane state.
#[derive(Debug, Clone, Default)]
pub struct MeshControlPlane {
    enabled: bool,
    initialized: bool,
    pub registry: ClusterRegistry,
    pub discovery: ServiceDiscovery,
    pub identity: IdentityManager,
    pub trust: TrustManager,
    pub connectivity: ConnectivityManager,
    pub tunnels: TunnelManager,
    pub dataplane: MeshDataPlane,
    pub load_balancer: LoadBalancer,
    pub policy: PolicyManager,
    pub health: HealthManager,
    pub reconciler: MeshReconciler,
    /// Configured WireGuard tunnel interface name (defaults to `orch-net0` when empty).
    pub tunnel_interface: String,
    /// Placement topology for BGP peers and WireGuard tunnel endpoints.
    pub topology: MeshTopologyMode,
    /// Behavior when the Mesh Controller is temporarily unreachable.
    pub disconnect_policy: DisconnectPolicy,
    /// Monotonically incremented desired-state version distributed to agents.
    pub desired_state_version: u64,
}

impl MeshControlPlane {
    pub fn new() -> Self {
        Self::default()
    }

    fn resolved_tunnel_interface(&self) -> &str {
        if self.tunnel_interface.is_empty() {
            "orch-net0"
        } else {
            &self.tunnel_interface
        }
    }

    /// Allocates the next unused BGP peer ASN, avoiding `local_asn` and all
    /// ASNs already assigned to existing peers.
    fn allocate_peer_asn(&self) -> u32 {
        let local_asn = self.dataplane.routing.frr.config.local_asn;
        let used: std::collections::HashSet<u32> = self
            .dataplane
            .routing
            .frr
            .peers
            .values()
            .map(|p| p.asn)
            .collect();
        let mut candidate = local_asn.saturating_add(1);
        while candidate == local_asn || used.contains(&candidate) {
            candidate = candidate.saturating_add(1);
        }
        candidate
    }

    /// Enables Orchestra Mesh.
    pub fn enable(&mut self) {
        self.enabled = true;
        info!("Orchestra Mesh enabled");
    }

    /// Disables Orchestra Mesh and tears down active tunnels/routes.
    pub fn disable(&mut self) {
        self.enabled = false;
        self.initialized = false;
        self.tunnels.clear();
        self.connectivity.clear();
        self.dataplane.clear();
        self.desired_state_version = self.desired_state_version.saturating_add(1);
        info!("Orchestra Mesh disabled");
    }

    /// Initializes the mesh control plane (must be enabled first).
    pub fn init(&mut self) -> Result<(), MeshError> {
        if !self.enabled {
            return Err(MeshError::NotEnabled);
        }
        self.initialized = true;
        info!("Orchestra Mesh initialized");
        Ok(())
    }

    /// Joins a Kubernetes cluster (Cilium or Calico) to Orchestra Mesh.
    pub fn join_cluster(
        &mut self,
        cluster_name: impl Into<String>,
        cni: CniPlugin,
        pod_cidr: Ipv4Net,
        service_cidr: Ipv4Net,
        gateway_ip: IpAddr,
        gateway_port: u16,
    ) -> Result<MeshClusterEntry, MeshError> {
        if !self.enabled {
            return Err(MeshError::NotEnabled);
        }
        if !self.initialized {
            return Err(MeshError::NotInitialized);
        }

        let name = cluster_name.into();
        let entry = MeshClusterEntry {
            name: name.clone(),
            cni,
            pod_cidr,
            service_cidr,
            gateway_ip,
            gateway_port,
            status: ClusterMeshStatus::Connected,
            joined_at: Utc::now(),
        };

        self.registry.register(entry.clone())?;
        self.identity.issue_cluster_identity(&name);
        let pub_key = format!("wg-pub-{name}");
        self.trust.register_bundle(&name, pub_key);
        self.health
            .record_cluster_health(&name, HealthState::Healthy, 1);

        // Establish full-mesh WireGuard tunnels and cross-cluster routes to existing peers.
        let peers: Vec<MeshClusterEntry> = self
            .registry
            .list()
            .into_iter()
            .filter(|c| c.name != name)
            .cloned()
            .collect();

        for peer in peers {
            self.tunnels
                .establish_tunnel(&name, &peer.name, peer.gateway_ip, peer.gateway_port);
            self.connectivity.mark_connected(&name, &peer.name, 1);
            let tunnel_iface = self.resolved_tunnel_interface().to_string();
            // Register BGP peering session for the remote cluster over WireGuard via FRR.
            if !self.dataplane.routing.frr.peers.contains_key(&peer.name) {
                let peer_asn = self.allocate_peer_asn();
                self.dataplane.routing.frr.add_peer(
                    &peer.name,
                    peer_asn,
                    peer.gateway_ip,
                    &tunnel_iface,
                    None,
                    vec![peer.pod_cidr],
                );
                let _ = self
                    .dataplane
                    .routing
                    .frr
                    .apply_event(&peer.name, BgpEvent::Start);
                let _ = self
                    .dataplane
                    .routing
                    .frr
                    .apply_event(&peer.name, BgpEvent::TcpConnected);
                let _ = self.dataplane.routing.frr.handle_message(
                    &peer.name,
                    BgpMessage::Open {
                        asn: peer_asn,
                        router_id: peer.gateway_ip,
                        hold_time_secs: 90,
                        auth_token: None,
                    },
                );
                let _ = self
                    .dataplane
                    .routing
                    .frr
                    .handle_message(&peer.name, BgpMessage::Keepalive);
                let _ = self.dataplane.routing.frr.handle_message(
                    &peer.name,
                    BgpMessage::Update(BgpUpdate {
                        advertised: vec![peer.pod_cidr],
                        next_hop: Some(peer.gateway_ip),
                        tunnel_interface: Some(tunnel_iface),
                        ..Default::default()
                    }),
                );
            }
            self.dataplane.routing.add_route(MeshRoute {
                source_cluster: name.clone(),
                target_cluster: peer.name.clone(),
                destination_cidr: peer.pod_cidr,
                next_hop: peer.gateway_ip,
                cni_target: peer.cni,
            });
            self.dataplane.routing.add_route(MeshRoute {
                source_cluster: peer.name.clone(),
                target_cluster: name.clone(),
                destination_cidr: entry.pod_cidr,
                next_hop: entry.gateway_ip,
                cni_target: entry.cni,
            });
        }

        self.desired_state_version = self.desired_state_version.saturating_add(1);
        self.reconcile();
        info!(cluster = %name, cni = ?cni, "Cluster joined Orchestra Mesh");
        Ok(entry)
    }

    /// Removes a cluster from Orchestra Mesh (`leave`).
    pub fn leave_cluster(&mut self, cluster_name: &str) -> Result<MeshClusterEntry, MeshError> {
        let removed = self.registry.deregister(cluster_name)?;
        self.identity.revoke_cluster_identity(cluster_name);
        self.trust.revoke_bundle(cluster_name);
        self.health.remove_cluster(cluster_name);
        self.discovery.remove_cluster_services(cluster_name);
        self.tunnels.remove_cluster_tunnels(cluster_name);
        self.connectivity.remove_cluster(cluster_name);
        self.dataplane.routing.frr.remove_peer(cluster_name);
        self.dataplane.routing.remove_cluster_routes(cluster_name);
        self.desired_state_version = self.desired_state_version.saturating_add(1);
        self.reconcile();
        info!(cluster = %cluster_name, "Cluster removed from Orchestra Mesh");
        Ok(removed)
    }

    /// Exports a service from a participating cluster into the global registry.
    pub fn export_service(
        &mut self,
        cluster_name: &str,
        namespace: &str,
        service_name: &str,
        endpoints: Vec<MeshEndpoint>,
    ) -> Result<(), MeshError> {
        if self.registry.get(cluster_name).is_none() {
            return Err(MeshError::ClusterNotFound(cluster_name.to_string()));
        }
        self.discovery
            .export_service(cluster_name, namespace, service_name, endpoints);
        self.desired_state_version = self.desired_state_version.saturating_add(1);
        Ok(())
    }

    /// Runs a reconciliation pass and updates `reconciler`.
    pub fn reconcile(&mut self) -> ReconciliationReport {
        let clusters = self.registry.list();
        let mut unhealthy = Vec::new();
        for c in &clusters {
            if !self.health.is_cluster_available(&c.name) {
                unhealthy.push(c.name.clone());
            }
        }
        let report = ReconciliationReport {
            clusters_reconciled: clusters.len(),
            tunnels_verified: self.tunnels.list().len(),
            routes_synced: self.dataplane.routing.list().len(),
            unhealthy_clusters: unhealthy,
        };
        self.reconciler.record_report(report.clone());
        report
    }

    /// Returns a summary of mesh status.
    pub fn status(&self) -> MeshStatusSummary {
        MeshStatusSummary {
            enabled: self.enabled,
            initialized: self.initialized,
            cluster_count: self.registry.len(),
            service_count: self.discovery.list().len(),
            tunnel_count: self.tunnels.list().len(),
            route_count: self.dataplane.routing.list().len(),
            desired_state_version: self.desired_state_version,
            topology: self.topology,
            disconnect_policy: self.disconnect_policy,
        }
    }

    /// Lists all global services.
    pub fn list_services(&self) -> Vec<&GlobalService> {
        self.discovery.list()
    }

    /// Lists all cross-cluster routes.
    pub fn list_routes(&self) -> &[MeshRoute] {
        self.dataplane.routing.list()
    }

    /// Lists inter-cluster connectivity links.
    pub fn list_connectivity(&self) -> Vec<&ConnectivityStatus> {
        self.connectivity.list()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_disconnect_policy_and_desired_state_versioning() {
        let retain = DisconnectPolicy::default();
        assert!(!retain.should_withdraw_on_stale());
        assert!(!retain.is_stale(100, 350));
        assert!(retain.is_stale(100, 450));

        let withdraw = DisconnectPolicy::WithdrawOnTimeout { timeout_secs: 60 };
        assert!(withdraw.should_withdraw_on_stale());
        assert!(!withdraw.is_stale(100, 160));
        assert!(withdraw.is_stale(100, 161));

        let mut cp = MeshControlPlane::new();
        assert_eq!(cp.status().desired_state_version, 0);
        assert_eq!(cp.status().topology, MeshTopologyMode::Gateway);
        cp.enable();
        cp.init().unwrap();
        cp.disable();
        assert_eq!(cp.status().desired_state_version, 1);
    }

    #[test]
    fn test_join_assigns_distinct_peer_asns() {
        use std::net::Ipv4Addr;

        let mut cp = MeshControlPlane::new();
        cp.enable();
        cp.init().unwrap();
        let local_asn = cp.dataplane.routing.frr.config.local_asn;

        cp.join_cluster(
            "cluster-a",
            CniPlugin::Cilium,
            "10.244.0.0/16".parse().unwrap(),
            "10.96.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            51820,
        )
        .unwrap();
        cp.join_cluster(
            "cluster-b",
            CniPlugin::Calico,
            "10.245.0.0/16".parse().unwrap(),
            "10.97.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 19, 0, 2)),
            51820,
        )
        .unwrap();
        cp.join_cluster(
            "cluster-c",
            CniPlugin::Cilium,
            "10.246.0.0/16".parse().unwrap(),
            "10.98.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 20, 0, 2)),
            51820,
        )
        .unwrap();

        let peers = cp.dataplane.routing.frr.list_peers();
        let mut seen = std::collections::HashSet::new();
        for peer in peers {
            assert_ne!(peer.asn, local_asn);
            assert!(
                seen.insert(peer.asn),
                "duplicate peer ASN {} assigned to '{}'",
                peer.asn,
                peer.cluster_name
            );
        }
    }
}
