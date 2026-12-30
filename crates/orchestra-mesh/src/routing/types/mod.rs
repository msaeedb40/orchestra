//! Shared BGP data models, FSM, messages, RIB, and route-filtering policy.
//!
//! Used by Orchestra Mesh's FRRouting (`frr`) BGP engine without bundling a
//! custom Rust BGP TCP daemon.

pub mod filter;
pub mod fsm;
pub mod messages;
pub mod rib;

use fsm::BgpState;
use ipnet::Ipv4Net;
use rib::BgpRouteEntry;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// Serializable snapshot of live BGP peers, sessions, advertisements, and routing table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BgpStatusSnapshot {
    pub enabled: bool,
    pub local_asn: u32,
    pub router_id: IpAddr,
    pub listen_port: u16,
    pub peer_count: usize,
    pub established_sessions: usize,
    pub peers: Vec<BgpPeer>,
    pub loc_rib: Vec<BgpRouteEntry>,
    pub rib_out: Vec<BgpRouteEntry>,
}

/// Configured BGP neighbor/peer representing a remote Orchestra Mesh cluster.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BgpPeer {
    pub cluster_name: String,
    pub asn: u32,
    pub address: IpAddr,
    pub tunnel_interface: String,
    pub state: BgpState,
    pub advertised_prefixes: Vec<Ipv4Net>,
    pub received_prefixes: Vec<Ipv4Net>,
}
