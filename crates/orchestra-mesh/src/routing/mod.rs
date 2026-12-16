//! Cross-cluster routing table management.

use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};

/// A cross-cluster route entry programmed by Orchestra Mesh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshRoute {
    pub source_cluster: String,
    pub target_cluster: String,
    pub destination_cidr: Ipv4Net,
    pub next_hop: IpAddr,
    pub cni_target: CniPlugin,
}

/// Manages cross-cluster routes without modifying local CNI routing tables.
#[derive(Debug, Clone, Default)]
pub struct RoutingManager {
    routes: Vec<MeshRoute>,
}

impl RoutingManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or updates a cross-cluster route.
    pub fn add_route(&mut self, route: MeshRoute) {
        self.routes.retain(|r| {
            !(r.source_cluster == route.source_cluster
                && r.target_cluster == route.target_cluster
                && r.destination_cidr == route.destination_cidr)
        });
        self.routes.push(route);
    }

    /// Resolves the best cross-cluster route for a destination IP from a source cluster.
    pub fn lookup(&self, source_cluster: &str, dest_ip: Ipv4Addr) -> Option<&MeshRoute> {
        self.routes
            .iter()
            .filter(|r| r.source_cluster == source_cluster && r.destination_cidr.contains(&dest_ip))
            .max_by_key(|r| r.destination_cidr.prefix_len())
    }

    /// Removes all routes involving a departing cluster.
    pub fn remove_cluster_routes(&mut self, cluster_name: &str) {
        self.routes
            .retain(|r| r.source_cluster != cluster_name && r.target_cluster != cluster_name);
    }

    /// Clears all cross-cluster routes.
    pub fn clear(&mut self) {
        self.routes.clear();
    }

    /// Lists all active mesh routes.
    pub fn list(&self) -> &[MeshRoute] {
        &self.routes
    }
}
