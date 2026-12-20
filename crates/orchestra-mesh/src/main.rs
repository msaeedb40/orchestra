//! Orchestra Mesh Agent long-running daemon entrypoint.

use orchestra_core::network::CniPlugin;
use orchestra_mesh::agent::{MeshAgent, MeshAgentConfig};
use orchestra_mesh::provider_adapters::linux::capabilities::preflight_wireguard;
use orchestra_mesh::reconciliation::MeshReconciler;
use std::time::Duration;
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
    let topology =
        std::env::var("ORCHESTRA_MESH_TOPOLOGY").unwrap_or_else(|_| "node".to_string());
    let reconcile_secs: u64 = std::env::var("ORCHESTRA_RECONCILE_INTERVAL_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(15);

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
        tunnel_interface,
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

    let mut reconciler = MeshReconciler::new();
    let mut interval = tokio::time::interval(Duration::from_secs(reconcile_secs.max(1)));

    loop {
        tokio::select! {
            _ = interval.tick() => {
                let _report = reconciler.reconcile_once(1, 0, agent.dataplane.routing.list().len(), Vec::new());
            }
            _ = tokio::signal::ctrl_c() => {
                info!(cluster = %cluster_name, "Shutting down orchestra-mesh agent");
                agent.stop();
                break;
            }
        }
    }
}
