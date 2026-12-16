//! Cross-cluster packet forwarding decisions.

use serde::{Deserialize, Serialize};
use std::net::IpAddr;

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
}
