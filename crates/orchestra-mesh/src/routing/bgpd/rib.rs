//! BGP Routing Information Bases (RIB-In, Loc-RIB, RIB-Out).

use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;

/// A single BGP route entry stored in RIB-In, Loc-RIB, or RIB-Out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BgpRouteEntry {
    pub prefix: Ipv4Net,
    pub peer_cluster: String,
    pub peer_asn: u32,
    pub next_hop: IpAddr,
    pub tunnel_interface: String,
    pub as_path: Vec<u32>,
    pub local_pref: u32,
}

/// Maintains per-peer RIB-In, best-path Loc-RIB, and outbound RIB-Out tables.
#[derive(Debug, Clone, Default)]
pub struct BgpRib {
    /// Routes received from each peer cluster: `(peer_cluster, prefix) -> entry`.
    rib_in: HashMap<(String, Ipv4Net), BgpRouteEntry>,
    /// Selected best routes per destination prefix.
    loc_rib: HashMap<Ipv4Net, BgpRouteEntry>,
    /// Locally originated prefixes advertised to peers.
    rib_out: HashMap<Ipv4Net, BgpRouteEntry>,
}

impl BgpRib {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or updates a route learned from a peer and recomputes Loc-RIB for that prefix.
    pub fn insert_rib_in(&mut self, entry: BgpRouteEntry) {
        let prefix = entry.prefix;
        self.rib_in
            .insert((entry.peer_cluster.clone(), prefix), entry);
        self.recompute_prefix(prefix);
    }

    /// Withdraws a prefix learned from a peer and recomputes Loc-RIB for that prefix.
    pub fn withdraw_rib_in(&mut self, peer_cluster: &str, prefix: Ipv4Net) {
        self.rib_in.remove(&(peer_cluster.to_string(), prefix));
        self.recompute_prefix(prefix);
    }

    /// Withdraws all routes learned from a departing/unhealthy peer.
    pub fn withdraw_peer(&mut self, peer_cluster: &str) {
        let prefixes: Vec<Ipv4Net> = self
            .rib_in
            .keys()
            .filter(|(peer, _)| peer == peer_cluster)
            .map(|(_, prefix)| *prefix)
            .collect();
        self.rib_in.retain(|(peer, _), _| peer != peer_cluster);
        for prefix in prefixes {
            self.recompute_prefix(prefix);
        }
    }

    /// Registers a locally originated prefix in RIB-Out.
    pub fn advertise_local(&mut self, entry: BgpRouteEntry) {
        self.rib_out.insert(entry.prefix, entry);
    }

    /// Withdraws a locally originated prefix from RIB-Out.
    pub fn withdraw_local(&mut self, prefix: Ipv4Net) {
        self.rib_out.remove(&prefix);
    }

    /// Returns all selected Loc-RIB routes sorted by prefix.
    pub fn loc_rib(&self) -> Vec<&BgpRouteEntry> {
        let mut items: Vec<&BgpRouteEntry> = self.loc_rib.values().collect();
        items.sort_by_key(|r| r.prefix);
        items
    }

    /// Returns all locally advertised RIB-Out routes sorted by prefix.
    pub fn rib_out(&self) -> Vec<&BgpRouteEntry> {
        let mut items: Vec<&BgpRouteEntry> = self.rib_out.values().collect();
        items.sort_by_key(|r| r.prefix);
        items
    }

    /// Returns the number of entries in RIB-In.
    pub fn rib_in_len(&self) -> usize {
        self.rib_in.len()
    }

    fn recompute_prefix(&mut self, prefix: Ipv4Net) {
        let best = self
            .rib_in
            .values()
            .filter(|r| r.prefix == prefix)
            .max_by(|a, b| {
                a.local_pref
                    .cmp(&b.local_pref)
                    .then_with(|| b.as_path.len().cmp(&a.as_path.len()))
                    .then_with(|| b.peer_asn.cmp(&a.peer_asn))
            })
            .cloned();

        match best {
            Some(entry) => {
                self.loc_rib.insert(prefix, entry);
            }
            None => {
                self.loc_rib.remove(&prefix);
            }
        }
    }
}
