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
use crate::routing::bgpd::fsm::BgpEvent;
use crate::routing::bgpd::messages::{BgpMessage, BgpUpdate};
use crate::service_discovery::{GlobalService, MeshEndpoint, ServiceDiscovery};
use crate::trust::TrustManager;
use crate::tunnel::TunnelManager;
use chrono::Utc;
use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use tracing::info;

/// High-level mesh operational status.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshStatusSummary {
    pub enabled: bool,
    pub initialized: bool,
    pub cluster_count: usize,
    pub service_count: usize,
    pub tunnel_count: usize,
    pub route_count: usize,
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
            // Register BGP peering session for the remote cluster over WireGuard.
            let peer_asn = self.dataplane.routing.bgpd.local_asn.saturating_add(1);
            if !self.dataplane.routing.bgpd.peers.contains_key(&peer.name) {
                self.dataplane.routing.bgpd.add_peer(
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
                    .bgpd
                    .apply_event(&peer.name, BgpEvent::Start);
                let _ = self
                    .dataplane
                    .routing
                    .bgpd
                    .apply_event(&peer.name, BgpEvent::TcpConnected);
                let _ = self.dataplane.routing.bgpd.handle_message(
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
                    .bgpd
                    .handle_message(&peer.name, BgpMessage::Keepalive);
                let _ = self.dataplane.routing.bgpd.handle_message(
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

        self.reconcile();
        info!(cluster = %name, cni = ?cni, "Cluster joined Orchestra Mesh");
        Ok(entry)
    }

    /// Removes a cluster from Orchestra Mesh (`deJoin`).
    pub fn dejoin_cluster(&mut self, cluster_name: &str) -> Result<MeshClusterEntry, MeshError> {
        let removed = self.registry.deregister(cluster_name)?;
        self.identity.revoke_cluster_identity(cluster_name);
        self.trust.revoke_bundle(cluster_name);
        self.health.remove_cluster(cluster_name);
        self.discovery.remove_cluster_services(cluster_name);
        self.tunnels.remove_cluster_tunnels(cluster_name);
        self.connectivity.remove_cluster(cluster_name);
        self.dataplane.routing.bgpd.remove_peer(cluster_name);
        self.dataplane.routing.remove_cluster_routes(cluster_name);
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
