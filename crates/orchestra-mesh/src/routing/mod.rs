//! Cross-cluster routing table management backed by isolated FRRouting (`frr`) `bgpd`.

pub mod engine;
pub mod frr;
pub mod types;

pub use engine::{BgpEngine, BgpEngineKind};
pub use frr::{FrrConfig, FrrEngine, FrrProcessState, FrrSupervisor};

use crate::error::MeshError;
use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};
use std::process::Command;

/// A cross-cluster route entry programmed by Orchestra Mesh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshRoute {
    pub source_cluster: String,
    pub target_cluster: String,
    pub destination_cidr: Ipv4Net,
    pub next_hop: IpAddr,
    pub cni_target: CniPlugin,
}

/// Manages cross-cluster routes using isolated FRR `bgpd` without modifying local CNI routing tables.
#[derive(Debug, Clone, Default)]
pub struct RoutingManager {
    routes: Vec<MeshRoute>,
    pub frr: FrrEngine,
    pub frr_supervisor: FrrSupervisor,
}

impl RoutingManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Initializes the isolated FRR `bgpd` configuration, `vtysh` socket directory,
    /// and returns the prepared `bgpd` start command if an FRR binary is installed.
    pub fn init_bgpd(&mut self) -> Result<Option<Command>, MeshError> {
        self.frr_supervisor.init_bgpd(&self.frr)
    }

    /// Synchronizes `MeshRoute` entries from FRR Loc-RIB for `source_cluster`.
    pub fn sync_from_frr(&mut self, source_cluster: &str, cni_target: CniPlugin) {
        self.routes.retain(|r| r.source_cluster != source_cluster);
        for entry in self.frr.rib.loc_rib() {
            self.routes.push(MeshRoute {
                source_cluster: source_cluster.to_string(),
                target_cluster: entry.peer_cluster.clone(),
                destination_cidr: entry.prefix,
                next_hop: entry.next_hop,
                cni_target,
            });
        }
    }

    /// Returns a formatted summary of live FRR BGP sessions and Loc-RIB routes
    /// suitable for `orchestra mesh routes list`.
    pub fn bgp_routes_summary(&self) -> Vec<String> {
        self.frr
            .rib
            .loc_rib()
            .into_iter()
            .map(|r| {
                let state = self
                    .frr
                    .peers
                    .get(&r.peer_cluster)
                    .map(|p| p.state.to_string())
                    .unwrap_or_else(|| "Unknown".to_string());
                format!(
                    "{} via {} dev {} [frr-bgp={} asn={} path={:?}]",
                    r.prefix, r.next_hop, r.tunnel_interface, state, r.peer_asn, r.as_path
                )
            })
            .collect()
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
