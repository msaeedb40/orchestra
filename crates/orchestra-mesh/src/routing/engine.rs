//! Engine-agnostic BGP routing abstraction for Orchestra Mesh.
//!
//! Orchestra Mesh uses isolated FRRouting (`frr`) `bgpd` as its BGP-4 engine.

use crate::error::MeshError;
use crate::provider_adapters::linux::backend::NetworkBackend;
use crate::routing::types::fsm::{BgpEvent, BgpState};
use crate::routing::types::messages::BgpMessage;
use crate::routing::types::{BgpPeer, BgpStatusSnapshot};
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::IpAddr;

/// Identifies which BGP routing engine backs Orchestra Mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BgpEngineKind {
    /// Isolated FRRouting (`bgpd`) engine adapter.
    #[default]
    Frr,
}

impl std::fmt::Display for BgpEngineKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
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
