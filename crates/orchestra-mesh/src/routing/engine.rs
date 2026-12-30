//! Engine-agnostic BGP routing abstraction for Orchestra Mesh.
//!
//! Allows Orchestra Mesh to run its native Rust `bgpd` daemon today while
//! keeping a clean boundary for an optional external engine (e.g., FRRouting)
//! if explicitly selected for a deployment.

use crate::error::MeshError;
use crate::provider_adapters::linux::backend::NetworkBackend;
use crate::routing::bgpd::fsm::{BgpEvent, BgpState};
use crate::routing::bgpd::messages::BgpMessage;
use crate::routing::bgpd::{BgpDaemon, BgpPeer, BgpStatusSnapshot};
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::IpAddr;

/// Identifies which BGP routing engine backs Orchestra Mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BgpEngineKind {
    /// Built-in native Rust BGP-4 daemon (`routing::bgpd`).
    #[default]
    NativeBgpd,
    /// Optional external FRRouting (`bgpd`) engine adapter.
    Frr,
}

impl std::fmt::Display for BgpEngineKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NativeBgpd => write!(f, "native-bgpd"),
            Self::Frr => write!(f, "frr"),
        }
    }
}

/// Engine-neutral contract for Orchestra-owned BGP sessions and route state.
pub trait BgpEngine: Send + Sync {
    /// Returns the kind of BGP engine implementation.
    fn kind(&self) -> BgpEngineKind;

    /// Returns the configured local Autonomous System Number.
    fn local_asn(&self) -> u32;

    /// Registers a BGP neighbor with its authentication token and prefix allowlist.
    fn add_peer(
        &mut self,
        cluster_name: &str,
        asn: u32,
        address: IpAddr,
        tunnel_interface: &str,
        auth_token: Option<String>,
        allowed_prefixes: Vec<Ipv4Net>,
    );

    /// Removes a peer and withdraws all routes learned from it.
    fn remove_peer(&mut self, peer_cluster: &str);

    /// Advances a peer's BGP state machine using `event`.
    fn apply_event(&mut self, peer_cluster: &str, event: BgpEvent) -> Result<BgpState, MeshError>;

    /// Processes an incoming BGP protocol message from `peer_cluster`.
    fn handle_message(
        &mut self,
        peer_cluster: &str,
        msg: BgpMessage,
    ) -> Result<BgpState, MeshError>;

    /// Advertises a local Pod CIDR into RIB-Out and established peers.
    fn advertise_local_prefix(&mut self, prefix: Ipv4Net, next_hop: IpAddr, tunnel_interface: &str);

    /// Withdraws a local Pod CIDR from RIB-Out and all peers.
    fn withdraw_local_prefix(&mut self, prefix: Ipv4Net);

    /// Synchronizes remote Loc-RIB entries into Orchestra's isolated routing table.
    fn sync_loc_rib_to_backend(
        &self,
        backend: &dyn NetworkBackend,
        previously_installed: &HashSet<(Ipv4Net, String)>,
    ) -> Result<HashSet<(Ipv4Net, String)>, MeshError>;

    /// Returns all peers sorted by cluster name.
    fn list_peers(&self) -> Vec<&BgpPeer>;

    /// Produces a serializable snapshot of engine state for observability and CLI output.
    fn status_snapshot(&self, enabled: bool, listen_port: u16) -> BgpStatusSnapshot;
}

impl BgpEngine for BgpDaemon {
    fn kind(&self) -> BgpEngineKind {
        BgpEngineKind::NativeBgpd
    }

    fn local_asn(&self) -> u32 {
        self.local_asn
    }

    fn add_peer(
        &mut self,
        cluster_name: &str,
        asn: u32,
        address: IpAddr,
        tunnel_interface: &str,
        auth_token: Option<String>,
        allowed_prefixes: Vec<Ipv4Net>,
    ) {
        BgpDaemon::add_peer(
            self,
            cluster_name,
            asn,
            address,
            tunnel_interface,
            auth_token,
            allowed_prefixes,
        );
    }

    fn remove_peer(&mut self, peer_cluster: &str) {
        BgpDaemon::remove_peer(self, peer_cluster);
    }

    fn apply_event(&mut self, peer_cluster: &str, event: BgpEvent) -> Result<BgpState, MeshError> {
        BgpDaemon::apply_event(self, peer_cluster, event)
    }

    fn handle_message(
        &mut self,
        peer_cluster: &str,
        msg: BgpMessage,
    ) -> Result<BgpState, MeshError> {
        BgpDaemon::handle_message(self, peer_cluster, msg)
    }

    fn advertise_local_prefix(
        &mut self,
        prefix: Ipv4Net,
        next_hop: IpAddr,
        tunnel_interface: &str,
    ) {
        BgpDaemon::advertise_local_prefix(self, prefix, next_hop, tunnel_interface);
    }

    fn withdraw_local_prefix(&mut self, prefix: Ipv4Net) {
        BgpDaemon::withdraw_local_prefix(self, prefix);
    }

    fn sync_loc_rib_to_backend(
        &self,
        backend: &dyn NetworkBackend,
        previously_installed: &HashSet<(Ipv4Net, String)>,
    ) -> Result<HashSet<(Ipv4Net, String)>, MeshError> {
        BgpDaemon::sync_loc_rib_to_backend(self, backend, previously_installed)
    }

    fn list_peers(&self) -> Vec<&BgpPeer> {
        BgpDaemon::list_peers(self)
    }

    fn status_snapshot(&self, enabled: bool, listen_port: u16) -> BgpStatusSnapshot {
        BgpDaemon::status_snapshot(self, enabled, listen_port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::bgpd::messages::BgpUpdate;
    use std::net::Ipv4Addr;

    #[test]
    fn test_bgp_engine_trait_with_native_bgpd() {
        let mut daemon = BgpDaemon::new(64512, IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)));
        let engine: &mut dyn BgpEngine = &mut daemon;

        assert_eq!(engine.kind(), BgpEngineKind::NativeBgpd);
        assert_eq!(engine.kind().to_string(), "native-bgpd");
        assert_eq!(engine.local_asn(), 64512);

        let peer_cidr: Ipv4Net = "10.245.0.0/16".parse().unwrap();
        let peer_ip = IpAddr::V4(Ipv4Addr::new(172, 19, 0, 2));
        engine.add_peer(
            "cluster-b",
            64513,
            peer_ip,
            "orch-wg0",
            Some("tok-1".to_string()),
            vec![peer_cidr],
        );
        assert_eq!(engine.list_peers().len(), 1);

        assert_eq!(
            engine.apply_event("cluster-b", BgpEvent::Start).unwrap(),
            BgpState::Connect
        );
        assert_eq!(
            engine
                .apply_event("cluster-b", BgpEvent::TcpConnected)
                .unwrap(),
            BgpState::OpenSent
        );
        engine
            .handle_message(
                "cluster-b",
                BgpMessage::Open {
                    asn: 64513,
                    router_id: peer_ip,
                    hold_time_secs: 90,
                    auth_token: Some("tok-1".to_string()),
                },
            )
            .unwrap();
        engine
            .handle_message("cluster-b", BgpMessage::Keepalive)
            .unwrap();
        engine
            .handle_message(
                "cluster-b",
                BgpMessage::Update(BgpUpdate {
                    advertised: vec![peer_cidr],
                    next_hop: Some(peer_ip),
                    tunnel_interface: Some("orch-wg0".to_string()),
                    ..Default::default()
                }),
            )
            .unwrap();

        let snap = engine.status_snapshot(true, 1790);
        assert_eq!(snap.established_sessions, 1);
        assert_eq!(snap.loc_rib.len(), 1);
        assert_eq!(snap.loc_rib[0].prefix, peer_cidr);

        engine.remove_peer("cluster-b");
        let after = engine.status_snapshot(true, 1790);
        assert_eq!(after.peer_count, 0);
        assert!(after.loc_rib.is_empty());
    }
}
