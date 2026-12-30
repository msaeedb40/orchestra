//! Orchestra Mesh Agent long-running daemon entrypoint.

use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use orchestra_mesh::agent::{MeshAgent, MeshAgentConfig};
use orchestra_mesh::control_plane::MeshControlPlane;
use orchestra_mesh::crd::{
    InClusterConfig, InClusterCurlClient, MeshCrdClient, load_mesh_from_json_file,
    reconcile_from_client, reconcile_mesh_resource, reconcile_meshvips_from_client,
};
use orchestra_mesh::data_plane::firewall::{ORCHESTRA_NFT_TABLE, apply_mesh_nftables_rules};
use orchestra_mesh::encryption::WireGuardKeyPair;
use orchestra_mesh::observability::{MeshMetrics, emit_audit_event, serve_metrics};
use orchestra_mesh::provider_adapters::linux::capabilities::preflight_wireguard;
use orchestra_mesh::provider_adapters::linux::routes::{
    ensure_orchestra_rule, replace_orchestra_route,
};
use orchestra_mesh::reconciliation::MeshReconciler;
use orchestra_mesh::tunnel::wireguard::{
    WireGuardPeerSpec, configure_peer, ensure_interface, fetch_peer_public_key,
    recommended_tunnel_mtu,
};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tracing::{info, warn};

#[tokio::main]
async fn main() {
    let cluster_name =
        std::env::var("ORCHESTRA_CLUSTER_NAME").unwrap_or_else(|_| "default".to_string());
    let cni = match std::env::var("ORCHESTRA_CNI").as_deref() {
        Ok("calico") => CniPlugin::Calico,
        _ => CniPlugin::Cilium,
    };
    let tunnel_interface =
        std::env::var("ORCHESTRA_MESH_IFACE").unwrap_or_else(|_| "orch-net0".to_string());
    let wireguard_port: u16 = std::env::var("ORCHESTRA_MESH_WIREGUARD_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(51820);
    let topology = std::env::var("ORCHESTRA_MESH_TOPOLOGY").unwrap_or_else(|_| "node".to_string());
    let reconcile_secs: u64 = std::env::var("ORCHESTRA_RECONCILE_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(15);

    let containerd_socket = std::env::var("CONTAINERD_SOCKET")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/run/containerd/containerd.sock".to_string());
    if std::path::Path::new(&containerd_socket).exists() {
        info!(socket = %containerd_socket, "Detected containerd socket");
    } else {
        warn!(socket = %containerd_socket, "containerd socket not found");
    }

    let wg_preflight = preflight_wireguard(wireguard_port);
    if !wg_preflight.ready() {
        warn!(
            wg_supported = wg_preflight.wireguard_supported,
            udp_port = wg_preflight.udp_port,
            udp_available = wg_preflight.udp_port_available,
            wg_tool = wg_preflight.wg_tool_available,
            "WireGuard preflight reported missing host prerequisites"
        );
    }

    let config = MeshAgentConfig {
        cluster_name: cluster_name.clone(),
        cni,
        tunnel_interface: tunnel_interface.clone(),
    };

    let mut agent = MeshAgent::new(config);
    if let Err(e) = agent.start() {
        eprintln!("Failed to start orchestra-mesh agent: {e}");
        std::process::exit(1);
    }

    info!(
        cluster = %cluster_name,
        topology = %topology,
        wireguard_port,
        reconcile_secs,
        "orchestra-mesh agent running"
    );

    let mesh_cr_path = std::env::var("ORCHESTRA_MESH_CR_PATH")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let mesh_name = std::env::var("ORCHESTRA_MESH_NAME")
        .ok()
        .filter(|s| !s.is_empty());
    let in_cluster_client = InClusterConfig::from_env().map(|in_cluster| {
        info!(
            api_server = %in_cluster.api_server,
            namespace = %in_cluster.namespace,
            "Detected in-cluster Kubernetes API environment for Mesh CRD integration"
        );
        let namespace = in_cluster.namespace.clone();
        (InClusterCurlClient::new(in_cluster), namespace)
    });

    let metrics_addr =
        std::env::var("ORCHESTRA_METRICS_ADDR").unwrap_or_else(|_| "0.0.0.0:9090".to_string());
    let metrics_port: u16 = metrics_addr
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or(9090);
    let peer_discovery_port: u16 = std::env::var("ORCHESTRA_PEER_DISCOVERY_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(metrics_port);
    let metrics = MeshMetrics::new();
    let metrics_server = metrics.clone();
    tokio::spawn(async move {
        if let Err(e) = serve_metrics(&metrics_addr, metrics_server).await {
            warn!(addr = %metrics_addr, error = %e, "Metrics server stopped");
        }
    });

    let mut control_plane = MeshControlPlane::new();
    control_plane.tunnel_interface = tunnel_interface.clone();
    let mut reconciler = MeshReconciler::new();
    let bgp_enabled = std::env::var("ORCHESTRA_MESH_BGP_ENABLED")
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);
    let bgp_local_asn_env = std::env::var("ORCHESTRA_MESH_BGP_LOCAL_ASN")
        .ok()
        .and_then(|v| v.parse::<u32>().ok());
    let bgp_local_asn: u32 = bgp_local_asn_env.unwrap_or(64512);
    let bgp_port: u16 = std::env::var("ORCHESTRA_MESH_BGP_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1790);
    control_plane.dataplane.routing.frr.config.local_asn = bgp_local_asn;
    control_plane.dataplane.routing.frr.config.listen_port = bgp_port;

    if bgp_enabled {
        match control_plane.dataplane.routing.init_bgpd() {
            Ok(Some(mut cmd)) => {
                eprintln!(
                    "[orchestra-mesh] initializing isolated FRR bgpd on port {bgp_port} (ASN {bgp_local_asn})"
                );
                match cmd.spawn() {
                    Ok(child) => {
                        let pid = child.id();
                        control_plane
                            .dataplane
                            .routing
                            .frr_supervisor
                            .mark_running(pid);
                        metrics.record_frr_state(true);
                        eprintln!("[orchestra-mesh] FRR bgpd started (pid={pid})");
                    }
                    Err(e) => {
                        let msg = format!("failed to spawn FRR bgpd: {e}");
                        control_plane
                            .dataplane
                            .routing
                            .frr_supervisor
                            .mark_failed(&msg);
                        metrics.record_frr_state(false);
                        eprintln!("[orchestra-mesh] {msg}");
                    }
                }
            }
            Ok(None) => {
                eprintln!(
                    "[orchestra-mesh] FRR bgpd config rendered at {}; binary not installed (build with --with-frr)",
                    control_plane.dataplane.routing.frr.config.config_path
                );
            }
            Err(e) => {
                control_plane
                    .dataplane
                    .routing
                    .frr_supervisor
                    .mark_failed(e.to_string());
                eprintln!("[orchestra-mesh] FRR bgpd init failed: {e}");
            }
        }
    }

    let wg_enabled = std::env::var("ORCHESTRA_MESH_WIREGUARD_ENABLED")
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);
    let nat_enabled = std::env::var("ORCHESTRA_MESH_NAT_ENABLED")
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);
    let wg_mtu: u16 = std::env::var("ORCHESTRA_MESH_MTU")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| recommended_tunnel_mtu(1492));
    let mut wg_keypair: Option<WireGuardKeyPair> = None;
    let mut wg_initialized = false;
    let mut nat_initialized = false;
    let mut configured_peers: HashMap<String, String> = HashMap::new();
    let mut discovered_peer_keys: HashMap<String, String> = HashMap::new();
    let mut interval = tokio::time::interval(Duration::from_secs(reconcile_secs.max(1)));

    loop {
        tokio::select! {
            _ = interval.tick() => {
                let started = Instant::now();
                if let Some(ref path) = mesh_cr_path {
                    match load_mesh_from_json_file(path)
                        .and_then(|resource| reconcile_mesh_resource(&mut control_plane, &resource))
                    {
                        Ok(status) => {
                            let elapsed_ms = started.elapsed().as_millis() as u64;
                            metrics.record_reconcile(
                                status.connected_clusters,
                                status.active_tunnels,
                                status.established_bgp_sessions,
                                elapsed_ms,
                            );
                            let _report = reconciler.reconcile_once(
                                status.connected_clusters,
                                status.active_tunnels,
                                status.established_bgp_sessions,
                                Vec::new(),
                            );
                            emit_audit_event("reconcile_file", &path.display().to_string(), "ok");
                            info!(
                                connected_clusters = status.connected_clusters,
                                active_tunnels = status.active_tunnels,
                                established_bgp_sessions = status.established_bgp_sessions,
                                "Reconciled Mesh CR desired state from file"
                            );
                        }
                        Err(e) => {
                            metrics.record_reconcile_error();
                            warn!(path = %path.display(), error = %e, "Mesh CR reconciliation failed");
                        }
                    }
                } else if let Some((ref client, ref namespace)) = in_cluster_client {
                    match reconcile_from_client(
                        client,
                        &mut control_plane,
                        namespace,
                        mesh_name.as_deref(),
                    ) {
                        Ok(Some((name, status))) => {
                            let elapsed_ms = started.elapsed().as_millis() as u64;
                            metrics.record_reconcile(
                                status.connected_clusters,
                                status.active_tunnels,
                                status.established_bgp_sessions,
                                elapsed_ms,
                            );
                            let _report = reconciler.reconcile_once(
                                status.connected_clusters,
                                status.active_tunnels,
                                status.established_bgp_sessions,
                                Vec::new(),
                            );
                            emit_audit_event("reconcile_cr", &format!("{namespace}/{name}"), "ok");
                            info!(
                                mesh = %name,
                                namespace = %namespace,
                                connected_clusters = status.connected_clusters,
                                active_tunnels = status.active_tunnels,
                                established_bgp_sessions = status.established_bgp_sessions,
                                "Reconciled Mesh CR and patched status"
                            );
                        }
                        Ok(None) => {
                            let elapsed_ms = started.elapsed().as_millis() as u64;
                            metrics.record_reconcile(0, 0, agent.dataplane.routing.list().len(), elapsed_ms);
                            let _report = reconciler.reconcile_once(0, 0, agent.dataplane.routing.list().len(), Vec::new());
                        }
                        Err(e) => {
                            metrics.record_reconcile_error();
                            warn!(namespace = %namespace, error = %e, "In-cluster Mesh CR reconciliation failed");
                        }
                    }

                    let mut remote_vip_ips: HashMap<String, Vec<String>> = HashMap::new();
                    match reconcile_meshvips_from_client(client, &mut control_plane, namespace) {
                        Ok(results) => {
                            for (vip_name, vip_status) in results {
                                emit_audit_event("reconcile_meshvip", &format!("{namespace}/{vip_name}"), "ok");
                                eprintln!(
                                    "[orchestra-mesh] reconciled MeshVIP {namespace}/{vip_name}: allocated={}/{} bgp={} wireguard={}",
                                    vip_status.allocated_count,
                                    vip_status.total_addresses,
                                    vip_status.bgp_advertised,
                                    vip_status.wireguard_enabled,
                                );
                                info!(
                                    meshvip = %vip_name,
                                    namespace = %namespace,
                                    allocated = vip_status.allocated_count,
                                    total = vip_status.total_addresses,
                                    bgp_advertised = vip_status.bgp_advertised,
                                    wireguard_enabled = vip_status.wireguard_enabled,
                                    "Reconciled MeshVIP CR and patched status"
                                );

                                // Record remote MeshVIP /32s for WireGuard AllowedIPs & program table 200 routes.
                                for alloc in &vip_status.allocated_addresses {
                                    if alloc.cluster != cluster_name
                                        && let Ok(IpAddr::V4(v4)) = alloc.address.parse::<IpAddr>()
                                    {
                                        let vip_cidr = format!("{v4}/32");
                                        let entry = remote_vip_ips
                                            .entry(alloc.cluster.clone())
                                            .or_default();
                                        if !entry.contains(&vip_cidr) {
                                            entry.push(vip_cidr);
                                        }
                                        if wg_enabled && wg_initialized {
                                            let vip_net = Ipv4Net::new(v4, 32).unwrap();
                                            let _ = ensure_orchestra_rule(vip_net);
                                            if let Err(e) = replace_orchestra_route(vip_net, &tunnel_interface, None) {
                                                eprintln!("[orchestra-mesh] failed to install VIP route {vip_net} via {tunnel_interface}: {e}");
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("[orchestra-mesh] MeshVIP reconciliation failed in {namespace}: {e}");
                            warn!(namespace = %namespace, error = %e, "In-cluster MeshVIP CR reconciliation failed");
                        }
                    }

                    // Sync local BGP ASN from Mesh CR when not explicitly overridden by env.
                    if bgp_enabled && bgp_local_asn_env.is_none()
                        && let Ok(meshes) = client.list_meshes(namespace)
                    {
                        for m in meshes {
                            if let Some(ref bgp) = m.spec.routing.bgp
                                && bgp.local_asn > 0
                            {
                                control_plane.dataplane.routing.frr.config.local_asn = bgp.local_asn;
                                break;
                            }
                        }
                    }

                    // Advertise local cluster Pod CIDR into FRR RIB-Out, refresh bgpd.conf & publish /bgp status snapshot.
                    if bgp_enabled {
                        use orchestra_mesh::routing::BgpEngine;
                        if let Some(local_entry) = control_plane.registry.get(&cluster_name).cloned() {
                            control_plane.dataplane.routing.frr.config.router_id = local_entry.gateway_ip;
                            control_plane.dataplane.routing.frr.advertise_local_prefix(
                                local_entry.pod_cidr,
                                local_entry.gateway_ip,
                                &tunnel_interface,
                            );
                        }
                        if control_plane
                            .dataplane
                            .routing
                            .frr_supervisor
                            .write_config_atomic(&control_plane.dataplane.routing.frr)
                            .is_ok()
                        {
                            metrics.record_frr_reload();
                        }
                        let bgp_snap = control_plane
                            .dataplane
                            .routing
                            .frr
                            .status_snapshot(bgp_enabled, bgp_port);
                        if let Ok(json) = serde_json::to_string_pretty(&bgp_snap) {
                            metrics.update_bgp_status(format!("{json}\n"));
                        }
                        eprintln!(
                            "[orchestra-mesh] frr-bgpd {}",
                            control_plane.dataplane.routing.frr.summary_line(bgp_port)
                        );
                    }

                    // Ensure Orchestra-owned WireGuard interface, peers & remote Pod CIDR routes in table 200.
                    if wg_enabled {
                        if wg_keypair.is_none() {
                            match WireGuardKeyPair::generate_with_wg() {
                                Ok(kp) => {
                                    eprintln!(
                                        "[orchestra-mesh] generated WireGuard keypair (pubkey={})",
                                        kp.public_key
                                    );
                                    metrics.update_wireguard_pubkey(kp.public_key.clone());
                                    wg_keypair = Some(kp);
                                }
                                Err(e) => {
                                    eprintln!("[orchestra-mesh] failed to generate WireGuard keypair: {e}");
                                }
                            }
                        }
                        if let Some(ref kp) = wg_keypair {
                            if !wg_initialized {
                                match ensure_interface(&tunnel_interface, wireguard_port, &kp.private_key, wg_mtu) {
                                    Ok(()) => {
                                        wg_initialized = true;
                                        eprintln!(
                                            "[orchestra-mesh] WireGuard interface {tunnel_interface} UP on UDP :{wireguard_port} (mtu={wg_mtu}, pubkey={})",
                                            kp.public_key
                                        );
                                    }
                                    Err(e) => {
                                        eprintln!("[orchestra-mesh] failed to bring up WireGuard {tunnel_interface}: {e}");
                                    }
                                }
                            }
                            if wg_initialized && nat_enabled && !nat_initialized {
                                match apply_mesh_nftables_rules(&tunnel_interface) {
                                    Ok(()) => {
                                        nat_initialized = true;
                                        eprintln!(
                                            "[orchestra-mesh] applied NAT/masquerade & forward rules in inet {ORCHESTRA_NFT_TABLE} for {tunnel_interface}"
                                        );
                                    }
                                    Err(e) => {
                                        eprintln!(
                                            "[orchestra-mesh] failed to apply NAT rules in inet {ORCHESTRA_NFT_TABLE}: {e}"
                                        );
                                    }
                                }
                            }
                            if wg_initialized {
                                // Build optional cluster -> (pubkey, keepalive, pod_cidrs) map from Mesh CR.
                                type CrPeerMeta = (Option<String>, Option<u16>, Vec<String>);
                                let mut cr_peer_meta: HashMap<String, CrPeerMeta> = HashMap::new();
                                if let Ok(meshes) = client.list_meshes(namespace) {
                                    for m in meshes {
                                        for c in m.spec.clusters {
                                            cr_peer_meta.insert(
                                                c.name,
                                                (
                                                    c.endpoint.public_key,
                                                    c.endpoint.persistent_keepalive,
                                                    c.networking.pod_cidr,
                                                ),
                                            );
                                        }
                                    }
                                }

                                for peer in control_plane.registry.list() {
                                    if peer.name == cluster_name {
                                        continue;
                                    }
                                    if let Err(e) = ensure_orchestra_rule(peer.pod_cidr) {
                                        eprintln!("[orchestra-mesh] failed to ensure rule for {}: {e}", peer.pod_cidr);
                                    }
                                    if let Err(e) = replace_orchestra_route(peer.pod_cidr, &tunnel_interface, None) {
                                        eprintln!("[orchestra-mesh] failed to install route {} via {tunnel_interface}: {e}", peer.pod_cidr);
                                    }

                                    // Resolve WireGuard peer public key:
                                    // 1. CR spec (endpoint.publicKey)
                                    // 2. Env var ORCHESTRA_PEER_<NAME>_PUBKEY
                                    // 3. Auto-detect via GET http://<peer_ip>:<peer_discovery_port>/wireguard/pubkey
                                    let env_key = format!(
                                        "ORCHESTRA_PEER_{}_PUBKEY",
                                        peer.name.to_ascii_uppercase().replace('-', "_")
                                    );
                                    let (cr_pubkey, cr_keepalive, cr_pod_cidrs) = cr_peer_meta
                                        .get(&peer.name)
                                        .cloned()
                                        .unwrap_or_else(|| (None, None, Vec::new()));
                                    let explicit_pubkey = cr_pubkey
                                        .filter(|s| !s.trim().is_empty())
                                        .or_else(|| std::env::var(&env_key).ok().filter(|s| !s.trim().is_empty()));
                                    let pubkey = explicit_pubkey.or_else(|| {
                                        let ip = peer.gateway_ip;
                                        match fetch_peer_public_key(ip, peer_discovery_port) {
                                            Ok(detected) => {
                                                if discovered_peer_keys.get(&peer.name) != Some(&detected) {
                                                    eprintln!(
                                                        "[orchestra-mesh] auto-detected WireGuard pubkey for {} from {ip}:{peer_discovery_port}: {detected}",
                                                        peer.name
                                                    );
                                                    discovered_peer_keys.insert(peer.name.clone(), detected.clone());
                                                }
                                                Some(detected)
                                            }
                                            Err(e) => {
                                                let cached = discovered_peer_keys.get(&peer.name).cloned();
                                                if cached.is_none() {
                                                    eprintln!(
                                                        "[orchestra-mesh] failed to auto-detect WireGuard pubkey for {}: {e}",
                                                        peer.name
                                                    );
                                                }
                                                cached
                                            }
                                        }
                                    });

                                    if let Some(pubkey) = pubkey {
                                        let mut allowed_ips: Vec<String> = if cr_pod_cidrs.is_empty() {
                                            vec![peer.pod_cidr.to_string()]
                                        } else {
                                            cr_pod_cidrs
                                        };
                                        if let Some(vips) = remote_vip_ips.get(&peer.name) {
                                            for vip in vips {
                                                if !allowed_ips.contains(vip) {
                                                    allowed_ips.push(vip.clone());
                                                }
                                            }
                                        }
                                        let keepalive = cr_keepalive.unwrap_or(25);
                                        let endpoint = SocketAddr::new(peer.gateway_ip, peer.gateway_port);
                                        let signature = format!(
                                            "{pubkey}|{endpoint}|{}|{keepalive}",
                                            allowed_ips.join(",")
                                        );
                                        if configured_peers.get(&peer.name) != Some(&signature) {
                                            let spec = WireGuardPeerSpec {
                                                public_key: pubkey.clone(),
                                                endpoint,
                                                allowed_ips: allowed_ips.clone(),
                                                persistent_keepalive: Some(keepalive),
                                            };
                                            match configure_peer(&tunnel_interface, &spec) {
                                                Ok(()) => {
                                                    configured_peers.insert(peer.name.clone(), signature);
                                                    eprintln!(
                                                        "[orchestra-mesh] configured WireGuard peer {} on {tunnel_interface}: endpoint={endpoint} allowed_ips={} keepalive={keepalive}",
                                                        peer.name,
                                                        allowed_ips.join(",")
                                                    );
                                                }
                                                Err(e) => {
                                                    eprintln!(
                                                        "[orchestra-mesh] failed to configure WireGuard peer {} on {tunnel_interface}: {e}",
                                                        peer.name
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else {
                    let elapsed_ms = started.elapsed().as_millis() as u64;
                    metrics.record_reconcile(1, 0, agent.dataplane.routing.list().len(), elapsed_ms);
                    let _report = reconciler.reconcile_once(1, 0, agent.dataplane.routing.list().len(), Vec::new());
                }
            }
            _ = tokio::signal::ctrl_c() => {
                info!(cluster = %cluster_name, "Shutting down orchestra-mesh agent");
                agent.stop();
                break;
            }
        }
    }
}
