//! Orchestra Mesh Agent long-running daemon entrypoint.

use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use orchestra_mesh::agent::{MeshAgent, MeshAgentConfig};
use orchestra_mesh::control_plane::MeshControlPlane;
use orchestra_mesh::crd::{
    InClusterConfig, InClusterCurlClient, load_mesh_from_json_file, reconcile_from_client,
    reconcile_mesh_resource, reconcile_meshvips_from_client,
};
use orchestra_mesh::encryption::WireGuardKeyPair;
use orchestra_mesh::observability::{MeshMetrics, emit_audit_event, serve_metrics};
use orchestra_mesh::provider_adapters::linux::capabilities::preflight_wireguard;
use orchestra_mesh::provider_adapters::linux::routes::{
    ensure_orchestra_rule, replace_orchestra_route,
};
use orchestra_mesh::reconciliation::MeshReconciler;
use orchestra_mesh::tunnel::wireguard::{ensure_interface, recommended_tunnel_mtu};
use std::net::IpAddr;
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
        std::env::var("ORCHESTRA_MESH_IFACE").unwrap_or_else(|_| "orch-wg0".to_string());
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
    let metrics = MeshMetrics::new();
    let metrics_server = metrics.clone();
    tokio::spawn(async move {
        if let Err(e) = serve_metrics(&metrics_addr, metrics_server).await {
            warn!(addr = %metrics_addr, error = %e, "Metrics server stopped");
        }
    });

    let mut control_plane = MeshControlPlane::new();
    let mut reconciler = MeshReconciler::new();
    let wg_enabled = std::env::var("ORCHESTRA_MESH_WIREGUARD_ENABLED")
        .map(|v| v != "false" && v != "0")
        .unwrap_or(true);
    let wg_mtu: u16 = std::env::var("ORCHESTRA_MESH_MTU")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| recommended_tunnel_mtu(1492));
    let mut wg_keypair: Option<WireGuardKeyPair> = None;
    let mut wg_initialized = false;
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

                                // Program remote MeshVIP /32 routes in Orchestra table 200.
                                if wg_enabled && wg_initialized {
                                    for alloc in &vip_status.allocated_addresses {
                                        if alloc.cluster != cluster_name
                                            && let Ok(IpAddr::V4(v4)) = alloc.address.parse::<IpAddr>()
                                        {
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

                    // Ensure Orchestra-owned WireGuard interface & remote Pod CIDR routes in table 200.
                    if wg_enabled {
                        if wg_keypair.is_none() {
                            match WireGuardKeyPair::generate_with_wg() {
                                Ok(kp) => {
                                    eprintln!(
                                        "[orchestra-mesh] generated WireGuard keypair (pubkey={})",
                                        kp.public_key
                                    );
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
                            if wg_initialized {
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
