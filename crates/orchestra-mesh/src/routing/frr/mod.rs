//! Optional FRRouting (`bgpd`) engine adapter for Orchestra Mesh.
//!
//! Operates strictly with Orchestra-owned configuration, PID, and `vtysh`
//! socket paths so it never touches Calico, Cilium, or host-default FRR
//! daemons under `/etc/frr` or `/var/run/frr`.

pub mod runtime;

pub use runtime::{
    FrrConfigReloadEvent, FrrPeerSummary, FrrProcessState, FrrSummaryReport, FrrSupervisor,
    parse_bgp_summary_json,
};

use crate::error::MeshError;
use crate::provider_adapters::linux::backend::NetworkBackend;
use crate::provider_adapters::linux::interfaces::is_orchestra_mesh_interface;
use crate::provider_adapters::linux::routes::ORCHESTRA_ROUTE_TABLE;
use crate::routing::engine::{BgpEngine, BgpEngineKind};
use crate::routing::types::filter::{PeerRoutePolicy, RouteFilter};
use crate::routing::types::fsm::{BgpEvent, BgpState, transition};
use crate::routing::types::messages::{BgpMessage, BgpUpdate};
use crate::routing::types::rib::{BgpRib, BgpRouteEntry};
use crate::routing::types::{BgpPeer, BgpStatusSnapshot};
use ipnet::{Ipv4Net, Ipv6Net};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr};

/// Default Orchestra-isolated FRR directory (avoids `/etc/frr` and `/var/run/frr`).
pub const ORCHESTRA_FRR_DIR: &str = "/run/orchestra/mesh/frr";

/// Configuration for an isolated Orchestra-managed FRR `bgpd` instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrrConfig {
    pub local_asn: u32,
    pub router_id: IpAddr,
    /// Non-default BGP listen port to avoid collisions with Calico/host BGP (179).
    pub listen_port: u16,
    /// Isolated config file path (must not reside under `/etc/frr`).
    pub config_path: String,
    /// Isolated `vtysh` Unix socket directory (must not reside under `/var/run/frr`).
    pub vtysh_socket_dir: String,
    /// Isolated PID file path.
    pub pid_file: String,
    /// Linux routing table ID owned by Orchestra Mesh.
    pub route_table_id: u32,
    /// Optional WireGuard tunnel interface bound via `neighbor <ip> update-source <iface>`.
    pub update_source_interface: Option<String>,
    /// Enable optional FRR BFD fast-failover (`neighbor <ip> bfd`) when `bfdd` is active.
    pub bfd_enabled: bool,
}

impl Default for FrrConfig {
    fn default() -> Self {
        Self {
            local_asn: 64512,
            router_id: IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
            listen_port: 1790,
            config_path: format!("{ORCHESTRA_FRR_DIR}/bgpd.conf"),
            vtysh_socket_dir: format!("{ORCHESTRA_FRR_DIR}/vty"),
            pid_file: format!("{ORCHESTRA_FRR_DIR}/bgpd.pid"),
            route_table_id: ORCHESTRA_ROUTE_TABLE,
            update_source_interface: None,
            bfd_enabled: false,
        }
    }
}

impl FrrConfig {
    /// Ensures FRR runtime paths are isolated from host-default FRR locations.
    pub fn validate_isolation(&self) -> Result<(), MeshError> {
        let forbidden_config_prefixes = ["/etc/frr", "/etc/quagga", "/etc/bird"];
        for prefix in forbidden_config_prefixes {
            if self.config_path.starts_with(prefix) {
                return Err(MeshError::BgpError(format!(
                    "refusing to use provider/host FRR config path '{}'",
                    self.config_path
                )));
            }
        }
        let forbidden_sock_prefixes = ["/var/run/frr", "/run/frr", "/var/run/bird", "/run/bird"];
        for prefix in forbidden_sock_prefixes {
            if self.vtysh_socket_dir.starts_with(prefix) {
                return Err(MeshError::BgpError(format!(
                    "refusing to use provider/host BGP socket dir '{}'",
                    self.vtysh_socket_dir
                )));
            }
        }
        if self.listen_port == 0 {
            return Err(MeshError::BgpError(
                "FRR listen_port must be non-zero".to_string(),
            ));
        }
        if let Some(ref iface) = self.update_source_interface
            && !is_orchestra_mesh_interface(iface)
        {
            return Err(MeshError::BgpError(format!(
                "FRR update_source_interface '{iface}' must be an Orchestra interface (orch-*)"
            )));
        }
        Ok(())
    }
}

/// FRRouting (`bgpd`) implementation of [`BgpEngine`].
///
/// Tracks authoritative desired peer, filter, and RIB state in Rust, renders
/// isolated FRR configuration (`bgpd.conf`) and `vtysh` invocations, and syncs
/// only authorized remote routes on Orchestra-owned interfaces.
#[derive(Debug, Clone)]
pub struct FrrEngine {
    pub config: FrrConfig,
    pub peers: HashMap<String, BgpPeer>,
    pub filter: RouteFilter,
    pub rib: BgpRib,
    /// Optional local IPv6 Pod CIDRs advertised under `address-family ipv6 unicast`.
    pub ipv6_local_prefixes: Vec<Ipv6Net>,
    /// Optional per-peer allowed IPv6 prefixes for inbound IPv6 prefix-lists.
    pub ipv6_peer_allowed: HashMap<String, Vec<Ipv6Net>>,
}

impl Default for FrrEngine {
    fn default() -> Self {
        Self {
            config: FrrConfig::default(),
            peers: HashMap::new(),
            filter: RouteFilter::new(),
            rib: BgpRib::new(),
            ipv6_local_prefixes: Vec::new(),
            ipv6_peer_allowed: HashMap::new(),
        }
    }
}

impl FrrEngine {
    /// Creates a new isolated `FrrEngine`, validating path isolation first.
    pub fn new(config: FrrConfig) -> Result<Self, MeshError> {
        config.validate_isolation()?;
        Ok(Self {
            config,
            peers: HashMap::new(),
            filter: RouteFilter::new(),
            rib: BgpRib::new(),
            ipv6_local_prefixes: Vec::new(),
            ipv6_peer_allowed: HashMap::new(),
        })
    }

    /// Registers a local IPv6 Pod CIDR to be rendered under `address-family ipv6 unicast`.
    pub fn advertise_ipv6_local_prefix(&mut self, prefix: Ipv6Net) {
        if !self.ipv6_local_prefixes.contains(&prefix) {
            self.ipv6_local_prefixes.push(prefix);
        }
    }

    /// Configures allowed inbound IPv6 prefixes for `peer_cluster`.
    pub fn set_ipv6_peer_allowed(&mut self, peer_cluster: &str, prefixes: Vec<Ipv6Net>) {
        self.ipv6_peer_allowed
            .insert(peer_cluster.to_string(), prefixes);
    }

    /// Rejects any configured peer address that falls inside an advertised local Pod CIDR
    /// (preventing BGP-over-WireGuard route recursion).
    pub fn validate_no_neighbor_recursion(&self) -> Result<(), MeshError> {
        for peer in self.list_peers() {
            match peer.address {
                IpAddr::V4(v4) => {
                    for entry in self.rib.rib_out() {
                        if entry.prefix.contains(&v4) {
                            return Err(MeshError::BgpError(format!(
                                "FRR neighbor '{}' ({v4}) is captured by advertised prefix {}",
                                peer.cluster_name, entry.prefix
                            )));
                        }
                    }
                }
                IpAddr::V6(v6) => {
                    for prefix in &self.ipv6_local_prefixes {
                        if prefix.contains(&v6) {
                            return Err(MeshError::BgpError(format!(
                                "FRR neighbor '{}' ({v6}) is captured by advertised IPv6 prefix {prefix}",
                                peer.cluster_name
                            )));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Formats a concise single-line summary of FRR peers, sessions, advertisements, and routes.
    pub fn summary_line(&self, listen_port: u16) -> String {
        let established = self
            .peers
            .values()
            .filter(|p| p.state == BgpState::Established)
            .count();
        format!(
            "engine=frr asn={} port={} peers={} established={} rib_in={} loc_rib={} rib_out={}",
            self.config.local_asn,
            listen_port,
            self.peers.len(),
            established,
            self.rib.rib_in_len(),
            self.rib.loc_rib().len(),
            self.rib.rib_out().len(),
        )
    }

    /// Builds `vtysh` CLI arguments bound strictly to Orchestra's isolated socket dir.
    pub fn vtysh_args(&self, command: &str) -> Vec<String> {
        vec![
            "--vty_socket".to_string(),
            self.config.vtysh_socket_dir.clone(),
            "-c".to_string(),
            command.to_string(),
        ]
    }

    /// Builds `bgpd` daemon startup arguments bound to Orchestra's isolated config and PID file.
    pub fn bgpd_daemon_args(&self) -> Vec<String> {
        vec![
            "-f".to_string(),
            self.config.config_path.clone(),
            "-i".to_string(),
            self.config.pid_file.clone(),
            "-p".to_string(),
            self.config.listen_port.to_string(),
            "--vty_socket".to_string(),
            self.config.vtysh_socket_dir.clone(),
            "-d".to_string(),
        ]
    }

    /// Renders an isolated FRR `bgpd.conf` with strict default-deny prefix-lists
    /// and route-maps for every configured peer, supporting optional `update-source`,
    /// dual-stack IPv6 address-family, and BFD fast failover.
    pub fn render_config(&self) -> String {
        let has_ipv6 = !self.ipv6_local_prefixes.is_empty()
            || self.ipv6_peer_allowed.values().any(|v| !v.is_empty());

        let mut out = String::new();
        let _ = writeln!(out, "! Managed by Orchestra Mesh (FrrEngine). Do not edit.");
        let _ = writeln!(
            out,
            "! Isolated route table: {}",
            self.config.route_table_id
        );
        let _ = writeln!(out, "frr defaults traditional");
        let _ = writeln!(out, "hostname orchestra-mesh-bgpd");
        if has_ipv6 {
            let _ = writeln!(out, "ipv6 forwarding");
        } else {
            let _ = writeln!(out, "no ipv6 forwarding");
        }
        let _ = writeln!(out, "!");
        let _ = writeln!(out, "router bgp {}", self.config.local_asn);
        let _ = writeln!(out, " bgp router-id {}", self.config.router_id);
        let _ = writeln!(out, " bgp listen-port {}", self.config.listen_port);
        let _ = writeln!(out, " no bgp ebgp-requires-policy");
        let _ = writeln!(out, " no bgp default ipv4-unicast");

        let peers = self.list_peers();
        for peer in &peers {
            let _ = writeln!(out, " neighbor {} remote-as {}", peer.address, peer.asn);
            let _ = writeln!(
                out,
                " neighbor {} description orchestra-peer-{}",
                peer.address, peer.cluster_name
            );
            if let Some(ref src_iface) = self.config.update_source_interface {
                let _ = writeln!(out, " neighbor {} update-source {src_iface}", peer.address);
            }
            if self.config.bfd_enabled {
                let _ = writeln!(out, " neighbor {} bfd", peer.address);
            }
        }

        let _ = writeln!(out, " !");
        let _ = writeln!(out, " address-family ipv4 unicast");
        for entry in self.rib.rib_out() {
            let _ = writeln!(out, "  network {}", entry.prefix);
        }
        for peer in &peers {
            let in_rm = format!("ORCH_IN_{}", sanitize_frr_name(&peer.cluster_name));
            let out_rm = format!("ORCH_OUT_{}", sanitize_frr_name(&peer.cluster_name));
            let _ = writeln!(out, "  neighbor {} activate", peer.address);
            let _ = writeln!(out, "  neighbor {} route-map {in_rm} in", peer.address);
            let _ = writeln!(out, "  neighbor {} route-map {out_rm} out", peer.address);
        }
        let _ = writeln!(out, " exit-address-family");

        if has_ipv6 {
            let _ = writeln!(out, " !");
            let _ = writeln!(out, " address-family ipv6 unicast");
            for prefix in &self.ipv6_local_prefixes {
                let _ = writeln!(out, "  network {prefix}");
            }
            for peer in &peers {
                let tag = sanitize_frr_name(&peer.cluster_name);
                let in_rm6 = format!("ORCH_IN6_{tag}");
                let out_rm6 = format!("ORCH_OUT6_{tag}");
                let _ = writeln!(out, "  neighbor {} activate", peer.address);
                let _ = writeln!(out, "  neighbor {} route-map {in_rm6} in", peer.address);
                let _ = writeln!(out, "  neighbor {} route-map {out_rm6} out", peer.address);
            }
            let _ = writeln!(out, " exit-address-family");
        }
        let _ = writeln!(out, "!");

        for peer in &peers {
            let tag = sanitize_frr_name(&peer.cluster_name);
            let pl_in = format!("ORCH_PL_IN_{tag}");
            let rm_in = format!("ORCH_IN_{tag}");
            let pl_out = format!("ORCH_PL_OUT_{tag}");
            let rm_out = format!("ORCH_OUT_{tag}");

            if let Some(policy) = self.filter.peer_policy(&peer.cluster_name) {
                for (idx, prefix) in policy.allowed_prefixes.iter().enumerate() {
                    let seq = (idx + 1) * 10;
                    let _ = writeln!(out, "ip prefix-list {pl_in} seq {seq} permit {prefix}");
                }
            }
            let _ = writeln!(out, "ip prefix-list {pl_in} seq 9999 deny any");
            let _ = writeln!(out, "route-map {rm_in} permit 10");
            let _ = writeln!(out, " match ip address prefix-list {pl_in}");
            let _ = writeln!(out, "route-map {rm_in} deny 9999");

            for (idx, entry) in self.rib.rib_out().into_iter().enumerate() {
                let seq = (idx + 1) * 10;
                let _ = writeln!(
                    out,
                    "ip prefix-list {pl_out} seq {seq} permit {}",
                    entry.prefix
                );
            }
            let _ = writeln!(out, "ip prefix-list {pl_out} seq 9999 deny any");
            let _ = writeln!(out, "route-map {rm_out} permit 10");
            let _ = writeln!(out, " match ip address prefix-list {pl_out}");
            let _ = writeln!(out, "route-map {rm_out} deny 9999");

            if has_ipv6 {
                let pl_in6 = format!("ORCH_PL_IN6_{tag}");
                let rm_in6 = format!("ORCH_IN6_{tag}");
                let pl_out6 = format!("ORCH_PL_OUT6_{tag}");
                let rm_out6 = format!("ORCH_OUT6_{tag}");

                if let Some(allowed6) = self.ipv6_peer_allowed.get(&peer.cluster_name) {
                    for (idx, prefix) in allowed6.iter().enumerate() {
                        let seq = (idx + 1) * 10;
                        let _ =
                            writeln!(out, "ipv6 prefix-list {pl_in6} seq {seq} permit {prefix}");
                    }
                }
                let _ = writeln!(out, "ipv6 prefix-list {pl_in6} seq 9999 deny any");
                let _ = writeln!(out, "route-map {rm_in6} permit 10");
                let _ = writeln!(out, " match ipv6 address prefix-list {pl_in6}");
                let _ = writeln!(out, "route-map {rm_in6} deny 9999");

                for (idx, prefix) in self.ipv6_local_prefixes.iter().enumerate() {
                    let seq = (idx + 1) * 10;
                    let _ = writeln!(out, "ipv6 prefix-list {pl_out6} seq {seq} permit {prefix}");
                }
                let _ = writeln!(out, "ipv6 prefix-list {pl_out6} seq 9999 deny any");
                let _ = writeln!(out, "route-map {rm_out6} permit 10");
                let _ = writeln!(out, " match ipv6 address prefix-list {pl_out6}");
                let _ = writeln!(out, "route-map {rm_out6} deny 9999");
            }
            let _ = writeln!(out, "!");
        }

        out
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

        for prefix in &update.withdrawn {
            self.rib.withdraw_rib_in(peer_cluster, *prefix);
            if let Some(peer) = self.peers.get_mut(peer_cluster) {
                peer.received_prefixes.retain(|p| p != prefix);
            }
        }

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

impl BgpEngine for FrrEngine {
    fn kind(&self) -> BgpEngineKind {
        BgpEngineKind::Frr
    }

    fn local_asn(&self) -> u32 {
        self.config.local_asn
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

    fn remove_peer(&mut self, peer_cluster: &str) {
        self.peers.remove(peer_cluster);
        self.filter.remove_peer_policy(peer_cluster);
        self.rib.withdraw_peer(peer_cluster);
    }

    fn apply_event(&mut self, peer_cluster: &str, event: BgpEvent) -> Result<BgpState, MeshError> {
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

    fn handle_message(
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

    fn advertise_local_prefix(
        &mut self,
        prefix: Ipv4Net,
        next_hop: IpAddr,
        tunnel_interface: &str,
    ) {
        self.rib.advertise_local(BgpRouteEntry {
            prefix,
            peer_cluster: "local".to_string(),
            peer_asn: self.config.local_asn,
            next_hop,
            tunnel_interface: tunnel_interface.to_string(),
            as_path: vec![self.config.local_asn],
            local_pref: 100,
        });
        for peer in self.peers.values_mut() {
            if peer.state == BgpState::Established && !peer.advertised_prefixes.contains(&prefix) {
                peer.advertised_prefixes.push(prefix);
            }
        }
    }

    fn withdraw_local_prefix(&mut self, prefix: Ipv4Net) {
        self.rib.withdraw_local(prefix);
        for peer in self.peers.values_mut() {
            peer.advertised_prefixes.retain(|p| *p != prefix);
        }
    }

    fn sync_loc_rib_to_backend(
        &self,
        backend: &dyn NetworkBackend,
        previously_installed: &HashSet<(Ipv4Net, String)>,
    ) -> Result<HashSet<(Ipv4Net, String)>, MeshError> {
        let mut desired: HashSet<(Ipv4Net, String)> = HashSet::new();
        for entry in self.rib.loc_rib() {
            if !is_orchestra_mesh_interface(&entry.tunnel_interface) {
                continue;
            }
            desired.insert((entry.prefix, entry.tunnel_interface.clone()));
            backend.ensure_rule(entry.prefix)?;
            backend.ensure_route(entry.prefix, &entry.tunnel_interface, None)?;
        }

        for (prefix, iface) in previously_installed.difference(&desired) {
            let _ = backend.delete_route(*prefix, iface);
            let _ = backend.delete_rule(*prefix);
        }

        Ok(desired)
    }

    fn list_peers(&self) -> Vec<&BgpPeer> {
        let mut items: Vec<&BgpPeer> = self.peers.values().collect();
        items.sort_by(|a, b| a.cluster_name.cmp(&b.cluster_name));
        items
    }

    fn status_snapshot(&self, enabled: bool, listen_port: u16) -> BgpStatusSnapshot {
        let peers: Vec<BgpPeer> = self.list_peers().into_iter().cloned().collect();
        let established_sessions = peers
            .iter()
            .filter(|p| p.state == BgpState::Established)
            .count();
        let loc_rib: Vec<BgpRouteEntry> = self.rib.loc_rib().into_iter().cloned().collect();
        let rib_out: Vec<BgpRouteEntry> = self.rib.rib_out().into_iter().cloned().collect();
        BgpStatusSnapshot {
            enabled,
            local_asn: self.config.local_asn,
            router_id: self.config.router_id,
            listen_port,
            peer_count: peers.len(),
            established_sessions,
            peers,
            loc_rib,
            rib_out,
        }
    }
}

fn sanitize_frr_name(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frr_isolation_rejects_host_default_paths() {
        let bad_cfg = FrrConfig {
            config_path: "/etc/frr/bgpd.conf".to_string(),
            ..Default::default()
        };
        assert!(FrrEngine::new(bad_cfg).is_err());

        let bad_sock = FrrConfig {
            vtysh_socket_dir: "/var/run/frr".to_string(),
            ..Default::default()
        };
        assert!(FrrEngine::new(bad_sock).is_err());

        let bad_port = FrrConfig {
            listen_port: 0,
            ..Default::default()
        };
        assert!(FrrEngine::new(bad_port).is_err());
    }

    #[test]
    fn test_frr_engine_trait_and_config_rendering() {
        let mut frr = FrrEngine::new(FrrConfig {
            local_asn: 64512,
            router_id: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
            listen_port: 1790,
            ..Default::default()
        })
        .unwrap();

        let local_cidr: Ipv4Net = "10.244.0.0/16".parse().unwrap();
        let peer_cidr: Ipv4Net = "10.245.0.0/16".parse().unwrap();
        let bad_cidr: Ipv4Net = "192.168.99.0/24".parse().unwrap();
        let peer_ip = IpAddr::V4(Ipv4Addr::new(172, 19, 0, 2));

        let engine: &mut dyn BgpEngine = &mut frr;
        assert_eq!(engine.kind(), BgpEngineKind::Frr);
        assert_eq!(engine.kind().to_string(), "frr");
        assert_eq!(engine.local_asn(), 64512);

        engine.advertise_local_prefix(
            local_cidr,
            IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            "orch-wg0",
        );
        engine.add_peer(
            "cluster-b",
            64513,
            peer_ip,
            "orch-wg0",
            Some("secret".to_string()),
            vec![peer_cidr],
        );

        engine.apply_event("cluster-b", BgpEvent::Start).unwrap();
        engine
            .apply_event("cluster-b", BgpEvent::TcpConnected)
            .unwrap();

        // Wrong token rejected.
        assert!(
            engine
                .handle_message(
                    "cluster-b",
                    BgpMessage::Open {
                        asn: 64513,
                        router_id: peer_ip,
                        hold_time_secs: 90,
                        auth_token: Some("wrong".to_string()),
                    },
                )
                .is_err()
        );

        engine
            .handle_message(
                "cluster-b",
                BgpMessage::Open {
                    asn: 64513,
                    router_id: peer_ip,
                    hold_time_secs: 90,
                    auth_token: Some("secret".to_string()),
                },
            )
            .unwrap();
        engine
            .handle_message("cluster-b", BgpMessage::Keepalive)
            .unwrap();

        // Unauthorized prefix rejected.
        assert!(
            engine
                .handle_message(
                    "cluster-b",
                    BgpMessage::Update(BgpUpdate {
                        advertised: vec![bad_cidr],
                        next_hop: Some(peer_ip),
                        tunnel_interface: Some("orch-wg0".to_string()),
                        ..Default::default()
                    }),
                )
                .is_err()
        );

        // Authorized prefix accepted.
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
        assert_eq!(snap.rib_out.len(), 1);

        let conf = frr.render_config();
        assert!(conf.contains("router bgp 64512"));
        assert!(conf.contains("bgp listen-port 1790"));
        assert!(conf.contains("neighbor 172.19.0.2 remote-as 64513"));
        assert!(conf.contains("network 10.244.0.0/16"));
        assert!(conf.contains("ip prefix-list ORCH_PL_IN_CLUSTER_B seq 10 permit 10.245.0.0/16"));
        assert!(conf.contains("ip prefix-list ORCH_PL_IN_CLUSTER_B seq 9999 deny any"));
        assert!(conf.contains("route-map ORCH_IN_CLUSTER_B deny 9999"));

        let vty = frr.vtysh_args("show bgp summary");
        assert_eq!(vty[0], "--vty_socket");
        assert!(vty[1].starts_with(ORCHESTRA_FRR_DIR));
    }

    #[test]
    fn test_frr_phase4_update_source_ipv6_bfd_and_anti_recursion() {
        // Non-Orchestra update_source interface rejected.
        let bad_src = FrrConfig {
            update_source_interface: Some("eth0".to_string()),
            ..Default::default()
        };
        assert!(FrrEngine::new(bad_src).is_err());

        let mut frr = FrrEngine::new(FrrConfig {
            local_asn: 64512,
            router_id: IpAddr::V4(Ipv4Addr::new(172, 24, 0, 3)),
            listen_port: 1790,
            update_source_interface: Some("orch-net0".to_string()),
            bfd_enabled: true,
            ..Default::default()
        })
        .unwrap();

        frr.advertise_local_prefix(
            "10.24.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 24, 0, 3)),
            "orch-net0",
        );
        frr.advertise_ipv6_local_prefix("fd00:10:24::/48".parse().unwrap());
        frr.add_peer(
            "mycluster1",
            64513,
            IpAddr::V4(Ipv4Addr::new(172, 24, 0, 4)),
            "orch-net0",
            None,
            vec!["10.36.0.0/16".parse().unwrap()],
        );
        frr.set_ipv6_peer_allowed("mycluster1", vec!["fd00:10:36::/48".parse().unwrap()]);

        // Valid peer outside advertised CIDR passes anti-recursion check.
        frr.validate_no_neighbor_recursion().unwrap();

        let conf = frr.render_config();
        assert!(conf.contains("ipv6 forwarding"));
        assert!(!conf.contains("no ipv6 forwarding"));
        assert!(conf.contains("neighbor 172.24.0.4 update-source orch-net0"));
        assert!(conf.contains("neighbor 172.24.0.4 bfd"));
        assert!(conf.contains("address-family ipv6 unicast"));
        assert!(conf.contains("network fd00:10:24::/48"));
        assert!(
            conf.contains("ipv6 prefix-list ORCH_PL_IN6_MYCLUSTER1 seq 10 permit fd00:10:36::/48")
        );
        assert!(conf.contains("ipv6 prefix-list ORCH_PL_IN6_MYCLUSTER1 seq 9999 deny any"));
        assert!(conf.contains("route-map ORCH_IN6_MYCLUSTER1 deny 9999"));

        // Peer IP inside advertised local CIDR must fail anti-recursion check.
        frr.add_peer(
            "bad-peer",
            64599,
            IpAddr::V4(Ipv4Addr::new(10, 24, 5, 5)),
            "orch-net0",
            None,
            vec!["10.99.0.0/16".parse().unwrap()],
        );
        assert!(frr.validate_no_neighbor_recursion().is_err());
    }
}
