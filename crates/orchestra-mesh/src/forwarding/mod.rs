//! Cross-cluster packet forwarding decisions and bidirectional return-path verification.

use crate::routing::RoutingManager;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};

/// Packet mark (`"ORCH"`) used to scope Orchestra Mesh policy-routing rules.
pub const ORCHESTRA_FWMARK: u32 = 0x4f52_4348;

/// Result of verifying forward and return routing paths between two Pods in different clusters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BidirectionalPathReport {
    pub source_cluster: String,
    pub target_cluster: String,
    pub forward_next_hop: Option<IpAddr>,
    pub return_next_hop: Option<IpAddr>,
    pub symmetric: bool,
    pub reason: String,
}

/// Forwarding action for a packet inspected by the Orchestra Mesh dataplane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForwardingAction {
    /// Deliver locally via the cluster's CNI dataplane (Cilium or Calico).
    LocalCni,
    /// Encapsulate and forward through an inter-cluster WireGuard tunnel.
    TunnelForward {
        target_cluster: String,
        next_hop: IpAddr,
    },
    /// Drop due to policy or unreachable destination.
    Drop { reason: String },
}

/// Returns true if the directional CNI pair is supported by Orchestra Mesh.
pub fn is_supported_cni_pair(source: CniPlugin, target: CniPlugin) -> bool {
    matches!(
        (source, target),
        (CniPlugin::Cilium, CniPlugin::Cilium)
            | (CniPlugin::Cilium, CniPlugin::Calico)
            | (CniPlugin::Calico, CniPlugin::Cilium)
            | (CniPlugin::Calico, CniPlugin::Calico)
    )
}

/// Evaluates forwarding decisions for cross-cluster traffic.
#[derive(Debug, Clone, Default)]
pub struct ForwardingEngine;

impl ForwardingEngine {
    pub fn new() -> Self {
        Self
    }

    /// Decides whether traffic stays on the local CNI or traverses a mesh tunnel.
    pub fn decide(
        &self,
        local_cluster: &str,
        target_cluster: &str,
        next_hop: Option<IpAddr>,
    ) -> ForwardingAction {
        if local_cluster == target_cluster {
            return ForwardingAction::LocalCni;
        }
        match next_hop {
            Some(ip) => ForwardingAction::TunnelForward {
                target_cluster: target_cluster.to_string(),
                next_hop: ip,
            },
            None => ForwardingAction::Drop {
                reason: format!("No route to remote cluster '{target_cluster}'"),
            },
        }
    }

    /// Verifies that both forward (`src -> dst`) and return (`dst -> src`) routes
    /// exist in `routing` and point symmetrically to each other's cluster.
    pub fn verify_bidirectional_path(
        &self,
        routing: &RoutingManager,
        source_cluster: &str,
        src_ip: Ipv4Addr,
        target_cluster: &str,
        dst_ip: Ipv4Addr,
    ) -> BidirectionalPathReport {
        let fwd = routing.lookup(source_cluster, dst_ip);
        let rev = routing.lookup(target_cluster, src_ip);

        match (fwd, rev) {
            (Some(f), Some(r))
                if f.target_cluster == target_cluster && r.target_cluster == source_cluster =>
            {
                BidirectionalPathReport {
                    source_cluster: source_cluster.to_string(),
                    target_cluster: target_cluster.to_string(),
                    forward_next_hop: Some(f.next_hop),
                    return_next_hop: Some(r.next_hop),
                    symmetric: true,
                    reason: "symmetric forward and return paths verified".to_string(),
                }
            }
            (Some(f), Some(r)) => BidirectionalPathReport {
                source_cluster: source_cluster.to_string(),
                target_cluster: target_cluster.to_string(),
                forward_next_hop: Some(f.next_hop),
                return_next_hop: Some(r.next_hop),
                symmetric: false,
                reason: format!(
                    "asymmetric path: forward targets '{}', return targets '{}'",
                    f.target_cluster, r.target_cluster
                ),
            },
            (Some(f), None) => BidirectionalPathReport {
                source_cluster: source_cluster.to_string(),
                target_cluster: target_cluster.to_string(),
                forward_next_hop: Some(f.next_hop),
                return_next_hop: None,
                symmetric: false,
                reason: format!("missing return route from '{target_cluster}' to {src_ip}"),
            },
            (None, Some(r)) => BidirectionalPathReport {
                source_cluster: source_cluster.to_string(),
                target_cluster: target_cluster.to_string(),
                forward_next_hop: None,
                return_next_hop: Some(r.next_hop),
                symmetric: false,
                reason: format!("missing forward route from '{source_cluster}' to {dst_ip}"),
            },
            (None, None) => BidirectionalPathReport {
                source_cluster: source_cluster.to_string(),
                target_cluster: target_cluster.to_string(),
                forward_next_hop: None,
                return_next_hop: None,
                symmetric: false,
                reason: "both forward and return routes are missing".to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::MeshRoute;

    #[test]
    fn test_four_cni_pairs_supported() {
        assert!(is_supported_cni_pair(CniPlugin::Cilium, CniPlugin::Cilium));
        assert!(is_supported_cni_pair(CniPlugin::Cilium, CniPlugin::Calico));
        assert!(is_supported_cni_pair(CniPlugin::Calico, CniPlugin::Cilium));
        assert!(is_supported_cni_pair(CniPlugin::Calico, CniPlugin::Calico));
    }

    #[test]
    fn test_bidirectional_return_path_verification() {
        let engine = ForwardingEngine::new();
        let mut routing = RoutingManager::new();
        routing.add_route(MeshRoute {
            source_cluster: "cluster-a".to_string(),
            target_cluster: "cluster-b".to_string(),
            destination_cidr: "10.245.0.0/16".parse().unwrap(),
            next_hop: IpAddr::V4(Ipv4Addr::new(172, 19, 0, 2)),
            cni_target: CniPlugin::Calico,
        });

        // Missing return path -> asymmetric.
        let one_way = engine.verify_bidirectional_path(
            &routing,
            "cluster-a",
            Ipv4Addr::new(10, 244, 1, 10),
            "cluster-b",
            Ipv4Addr::new(10, 245, 2, 20),
        );
        assert!(!one_way.symmetric);
        assert!(one_way.forward_next_hop.is_some());
        assert!(one_way.return_next_hop.is_none());

        // Add return path -> symmetric.
        routing.add_route(MeshRoute {
            source_cluster: "cluster-b".to_string(),
            target_cluster: "cluster-a".to_string(),
            destination_cidr: "10.244.0.0/16".parse().unwrap(),
            next_hop: IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            cni_target: CniPlugin::Cilium,
        });
        let both_ways = engine.verify_bidirectional_path(
            &routing,
            "cluster-a",
            Ipv4Addr::new(10, 244, 1, 10),
            "cluster-b",
            Ipv4Addr::new(10, 245, 2, 20),
        );
        assert!(both_ways.symmetric);
        assert!(both_ways.forward_next_hop.is_some());
        assert!(both_ways.return_next_hop.is_some());
    }
}
