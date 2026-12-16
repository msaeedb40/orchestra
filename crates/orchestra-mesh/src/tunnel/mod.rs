//! Inter-cluster WireGuard tunnel management.

use crate::encapsulation::{EncapsulationHeader, EncapsulationType};
use crate::encryption::EncryptionMode;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;

/// State of an inter-cluster tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TunnelState {
    Up,
    Down,
}

/// Represents a bidirectional encrypted tunnel between two mesh clusters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshTunnel {
    pub id: String,
    pub local_cluster: String,
    pub remote_cluster: String,
    pub remote_endpoint_ip: IpAddr,
    pub remote_port: u16,
    pub encryption: EncryptionMode,
    pub encapsulation: EncapsulationType,
    pub mtu: u16,
    pub state: TunnelState,
}

/// Manages inter-cluster tunnels independently of Cilium or Calico.
#[derive(Debug, Clone, Default)]
pub struct TunnelManager {
    tunnels: HashMap<String, MeshTunnel>,
}

impl TunnelManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Establishes (or updates) a WireGuard tunnel between two clusters.
    pub fn establish_tunnel(
        &mut self,
        local_cluster: &str,
        remote_cluster: &str,
        remote_endpoint_ip: IpAddr,
        remote_port: u16,
    ) -> MeshTunnel {
        let id = format!("wg-{local_cluster}-{remote_cluster}");
        let encap = EncapsulationHeader::default();
        let tunnel = MeshTunnel {
            id: id.clone(),
            local_cluster: local_cluster.to_string(),
            remote_cluster: remote_cluster.to_string(),
            remote_endpoint_ip,
            remote_port,
            encryption: EncryptionMode::WireGuard,
            encapsulation: encap.encap_type,
            mtu: encap.mtu,
            state: TunnelState::Up,
        };
        self.tunnels.insert(id, tunnel.clone());
        tunnel
    }

    /// Removes all tunnels associated with a departing cluster.
    pub fn remove_cluster_tunnels(&mut self, cluster_name: &str) {
        self.tunnels
            .retain(|_, t| t.local_cluster != cluster_name && t.remote_cluster != cluster_name);
    }

    /// Clears all tunnels.
    pub fn clear(&mut self) {
        self.tunnels.clear();
    }

    /// Lists all active tunnels sorted by ID.
    pub fn list(&self) -> Vec<&MeshTunnel> {
        let mut items: Vec<&MeshTunnel> = self.tunnels.values().collect();
        items.sort_by(|a, b| a.id.cmp(&b.id));
        items
    }
}
