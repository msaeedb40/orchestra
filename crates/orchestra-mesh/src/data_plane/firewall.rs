//! Orchestra-owned firewall table and chain definitions.
//!
//! Ensures cross-cluster forwarding, NAT/masquerade, and policy hooks live
//! exclusively inside `inet orchestra_mesh`, never mutating Cilium or Calico
//! iptables/nftables chains.

use crate::error::MeshError;
use crate::provider_adapters::linux::interfaces::is_orchestra_mesh_interface;

/// Dedicated nftables table owned exclusively by Orchestra Mesh.
pub const ORCHESTRA_NFT_TABLE: &str = "orchestra_mesh";
pub const ORCHESTRA_CHAIN_FORWARD: &str = "orch_mesh_forward";
pub const ORCHESTRA_CHAIN_POSTROUTING: &str = "orch_mesh_postrouting";
pub const ORCHESTRA_CHAIN_POLICY: &str = "orch_mesh_policy";

/// Renders an idempotent nftables ruleset scoped solely to `inet orchestra_mesh`
/// for the given Orchestra-owned tunnel interface (`orch-*`).
pub fn render_mesh_nftables_rules(tunnel_interface: &str) -> Result<String, MeshError> {
    if !is_orchestra_mesh_interface(tunnel_interface) {
        return Err(MeshError::DataplaneError(format!(
            "refusing to generate firewall rules for non-Orchestra interface '{tunnel_interface}'"
        )));
    }

    Ok(format!(
        "table inet {ORCHESTRA_NFT_TABLE} {{\n\
         \tchain {ORCHESTRA_CHAIN_FORWARD} {{\n\
         \t\ttype filter hook forward priority filter + 10; policy accept;\n\
         \t\tiifname \"{tunnel_interface}\" counter accept\n\
         \t\toifname \"{tunnel_interface}\" counter accept\n\
         \t}}\n\
         \tchain {ORCHESTRA_CHAIN_POLICY} {{\n\
         \t\ttype filter hook forward priority filter + 15; policy accept;\n\
         \t}}\n\
         \tchain {ORCHESTRA_CHAIN_POSTROUTING} {{\n\
         \t\ttype nat hook postrouting priority srcnat + 10; policy accept;\n\
         \t\toifname \"{tunnel_interface}\" counter masquerade\n\
         \t}}\n\
         }}\n"
    ))
}
