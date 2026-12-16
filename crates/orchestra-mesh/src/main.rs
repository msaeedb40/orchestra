//! Orchestra Mesh Agent binary entrypoint.

use orchestra_core::network::CniPlugin;
use orchestra_mesh::agent::{MeshAgent, MeshAgentConfig};

fn main() {
    let config = MeshAgentConfig {
        cluster_name: std::env::var("ORCHESTRA_CLUSTER_NAME")
            .unwrap_or_else(|_| "default".to_string()),
        cni: match std::env::var("ORCHESTRA_CNI").as_deref() {
            Ok("calico") => CniPlugin::Calico,
            _ => CniPlugin::Cilium,
        },
        tunnel_interface: std::env::var("ORCHESTRA_MESH_IFACE")
            .unwrap_or_else(|_| "orch-wg0".to_string()),
    };

    let mut agent = MeshAgent::new(config);
    if let Err(e) = agent.start() {
        eprintln!("Failed to start orchestra-mesh agent: {e}");
        std::process::exit(1);
    }
    println!(
        "orchestra-mesh agent initialized for cluster '{}'",
        agent.config.cluster_name
    );
}
