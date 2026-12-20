//! Native Rust BGP daemon (`bgpd`) for Orchestra Mesh cross-cluster routing.

pub mod filter;
pub mod fsm;
pub mod messages;
pub mod rib;

use crate::error::MeshError;
use filter::{PeerRoutePolicy, RouteFilter};
use fsm::{BgpEvent, BgpState, transition};
use ipnet::Ipv4Net;
use messages::{BgpMessage, BgpUpdate};
use rib::{BgpRib, BgpRouteEntry};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;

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

/// Manages BGP peering sessions, authentication, route filtering, and RIB tables.
#[derive(Debug, Clone)]
pub struct BgpDaemon {
    pub local_asn: u32,
    pub router_id: IpAddr,
    pub peers: HashMap<String, BgpPeer>,
    pub filter: RouteFilter,
    pub rib: BgpRib,
}

impl Default for BgpDaemon {
    fn default() -> Self {
        Self {
            local_asn: 64512,
            router_id: IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1)),
            peers: HashMap::new(),
            filter: RouteFilter::new(),
            rib: BgpRib::new(),
        }
    }
}

impl BgpDaemon {
    pub fn new(local_asn: u32, router_id: IpAddr) -> Self {
        Self {
            local_asn,
            router_id,
            ..Self::default()
        }
    }

    /// Registers a BGP neighbor with its authentication and prefix policy.
    pub fn add_peer(
        &mut self,
        cluster_name: &str,
        asn: u32,
        address: IpAddr,
        tunnel_interface: &str,
        auth_token: Option<String>,
        allowed_prefixes: Vec<Ipv4Net>,
    ) {
        self.peers.insert(
            cluster_name.to_string(),
            BgpPeer {
                cluster_name: cluster_name.to_string(),
                asn,
                address,
                tunnel_interface: tunnel_interface.to_string(),
                state: BgpState::Idle,
                advertised_prefixes: Vec::new(),
                received_prefixes: Vec::new(),
            },
        );
        self.filter.set_peer_policy(PeerRoutePolicy {
            peer_cluster: cluster_name.to_string(),
            expected_asn: asn,
            auth_token,
            allowed_prefixes,
        });
    }

    /// Advances a peer's BGP FSM by applying `event`.
    pub fn apply_event(
        &mut self,
        peer_cluster: &str,
        event: BgpEvent,
    ) -> Result<BgpState, MeshError> {
        let peer = self
            .peers
            .get_mut(peer_cluster)
            .ok_or_else(|| MeshError::BgpError(format!("unknown BGP peer '{peer_cluster}'")))?;
        peer.state = transition(peer.state, event);
        if matches!(event, BgpEvent::Stop | BgpEvent::ReceivedNotification) {
            peer.received_prefixes.clear();
            self.rib.withdraw_peer(peer_cluster);
        }
        Ok(peer.state)
    }

    /// Processes an incoming BGP message from `peer_cluster`.
    pub fn handle_message(
        &mut self,
        peer_cluster: &str,
        msg: BgpMessage,
    ) -> Result<BgpState, MeshError> {
        match msg {
            BgpMessage::Open {
                asn, auth_token, ..
            } => {
                self.filter
                    .authenticate_peer(peer_cluster, asn, auth_token.as_deref())?;
                self.apply_event(peer_cluster, BgpEvent::ReceivedOpen)
            }
            BgpMessage::Keepalive => self.apply_event(peer_cluster, BgpEvent::ReceivedKeepalive),
            BgpMessage::Notification { .. } => {
                self.apply_event(peer_cluster, BgpEvent::ReceivedNotification)
            }
            BgpMessage::Update(update) => {
                self.apply_update(peer_cluster, update)?;
                self.peers
                    .get(peer_cluster)
                    .map(|p| p.state)
                    .ok_or_else(|| {
                        MeshError::BgpError(format!("unknown BGP peer '{peer_cluster}'"))
                    })
            }
        }
    }

    /// Advertises a local Pod CIDR into RIB-Out and records it for all established peers.
    pub fn advertise_local_prefix(
        &mut self,
        prefix: Ipv4Net,
        next_hop: IpAddr,
        tunnel_interface: &str,
    ) {
        self.rib.advertise_local(BgpRouteEntry {
            prefix,
            peer_cluster: "local".to_string(),
            peer_asn: self.local_asn,
            next_hop,
            tunnel_interface: tunnel_interface.to_string(),
            as_path: vec![self.local_asn],
            local_pref: 100,
        });
        for peer in self.peers.values_mut() {
            if peer.state == BgpState::Established && !peer.advertised_prefixes.contains(&prefix) {
                peer.advertised_prefixes.push(prefix);
            }
        }
    }

    /// Withdraws a local Pod CIDR from RIB-Out and all peers.
    pub fn withdraw_local_prefix(&mut self, prefix: Ipv4Net) {
        self.rib.withdraw_local(prefix);
        for peer in self.peers.values_mut() {
            peer.advertised_prefixes.retain(|p| *p != prefix);
        }
    }

    /// Removes a peer and withdraws all routes learned from it.
    pub fn remove_peer(&mut self, peer_cluster: &str) {
        self.peers.remove(peer_cluster);
        self.filter.remove_peer_policy(peer_cluster);
        self.rib.withdraw_peer(peer_cluster);
    }

    /// Returns all peers sorted by cluster name.
    pub fn list_peers(&self) -> Vec<&BgpPeer> {
        let mut items: Vec<&BgpPeer> = self.peers.values().collect();
        items.sort_by(|a, b| a.cluster_name.cmp(&b.cluster_name));
        items
    }

    fn apply_update(&mut self, peer_cluster: &str, update: BgpUpdate) -> Result<(), MeshError> {
        let (peer_asn, peer_next_hop, peer_iface, peer_state) = self
            .peers
            .get(peer_cluster)
            .map(|p| (p.asn, p.address, p.tunnel_interface.clone(), p.state))
            .ok_or_else(|| MeshError::BgpError(format!("unknown BGP peer '{peer_cluster}'")))?;

        if peer_state != BgpState::Established {
            return Err(MeshError::BgpError(format!(
                "ignoring UPDATE from peer '{peer_cluster}' in state {peer_state}"
            )));
        }

        // Process withdrawals first.
        for prefix in &update.withdrawn {
            self.rib.withdraw_rib_in(peer_cluster, *prefix);
            if let Some(peer) = self.peers.get_mut(peer_cluster) {
                peer.received_prefixes.retain(|p| p != prefix);
            }
        }

        // Snapshot existing remote routes for overlap validation.
        let existing: Vec<(String, Ipv4Net)> = self
            .rib
            .loc_rib()
            .into_iter()
            .map(|r| (r.peer_cluster.clone(), r.prefix))
            .collect();

        let next_hop = update.next_hop.unwrap_or(peer_next_hop);
        let tunnel_interface = update.tunnel_interface.unwrap_or(peer_iface);

        for prefix in update.advertised {
            self.filter
                .validate_advertisement(peer_cluster, prefix, &existing)?;

            self.rib.insert_rib_in(BgpRouteEntry {
                prefix,
                peer_cluster: peer_cluster.to_string(),
                peer_asn,
                next_hop,
                tunnel_interface: tunnel_interface.clone(),
                as_path: if update.as_path.is_empty() {
                    vec![peer_asn]
                } else {
                    update.as_path.clone()
                },
                local_pref: 100,
            });
            if let Some(peer) = self.peers.get_mut(peer_cluster)
                && !peer.received_prefixes.contains(&prefix)
            {
                peer.received_prefixes.push(prefix);
            }
        }

        Ok(())
    }
}
