//! Inter-cluster WireGuard tunnel management.

pub mod wireguard;

use crate::encapsulation::{EncapsulationHeader, EncapsulationType};
use crate::encryption::{EncryptionMode, WireGuardPeerStats};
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
    pub interface_name: String,
    pub local_cluster: String,
    pub remote_cluster: String,
    pub remote_endpoint_ip: IpAddr,
    pub remote_port: u16,
    pub allowed_ips: Vec<String>,
    pub peer_public_key: Option<String>,
    pub encryption: EncryptionMode,
    pub encapsulation: EncapsulationType,
    pub mtu: u16,
    pub state: TunnelState,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub last_handshake_age_secs: Option<u64>,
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
            interface_name: "orch-wg0".to_string(),
            local_cluster: local_cluster.to_string(),
            remote_cluster: remote_cluster.to_string(),
            remote_endpoint_ip,
            remote_port,
            allowed_ips: Vec::new(),
            peer_public_key: None,
            encryption: EncryptionMode::WireGuard,
            encapsulation: encap.encap_type,
            mtu: encap.mtu,
            state: TunnelState::Up,
            rx_bytes: 0,
            tx_bytes: 0,
            last_handshake_age_secs: None,
        };
        self.tunnels.insert(id, tunnel.clone());
        tunnel
    }

    /// Applies live WireGuard peer telemetry counters to matching tunnels.
    pub fn apply_peer_telemetry(&mut self, stats: &WireGuardPeerStats, now_epoch: u64) -> bool {
        let mut updated = false;
        let age = stats.handshake_age_secs(now_epoch);
        for tunnel in self.tunnels.values_mut() {
            if tunnel.peer_public_key.as_deref() == Some(stats.public_key.as_str()) {
                tunnel.rx_bytes = stats.rx_bytes;
                tunnel.tx_bytes = stats.tx_bytes;
                tunnel.last_handshake_age_secs = age;
                tunnel.state = match age {
                    Some(secs) if secs <= 300 => TunnelState::Up,
                    _ => TunnelState::Down,
                };
                updated = true;
            }
        }
        updated
    }

    /// Updates the underlay endpoint IP/port for a remote cluster's tunnel
    /// (supports dynamic public/NAT IP changes across regions or clouds).
    pub fn update_peer_endpoint(
        &mut self,
        remote_cluster: &str,
        new_endpoint_ip: IpAddr,
        new_port: u16,
    ) -> usize {
        let mut updated = 0;
        for tunnel in self.tunnels.values_mut() {
            if tunnel.remote_cluster == remote_cluster {
                tunnel.remote_endpoint_ip = new_endpoint_ip;
                tunnel.remote_port = new_port;
                updated += 1;
            }
        }
        updated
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn test_update_peer_endpoint_for_dynamic_public_ip() {
        let mut mgr = TunnelManager::new();
        mgr.establish_tunnel(
            "cluster-a",
            "cluster-b",
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10)),
            51820,
        );
        let new_ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 42));
        assert_eq!(mgr.update_peer_endpoint("cluster-b", new_ip, 51821), 1);
        let tunnel = &mgr.list()[0];
        assert_eq!(tunnel.remote_endpoint_ip, new_ip);
        assert_eq!(tunnel.remote_port, 51821);
    }
}
