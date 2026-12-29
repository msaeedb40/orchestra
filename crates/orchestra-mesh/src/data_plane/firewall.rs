//! Orchestra-owned firewall table and chain definitions.
//!
//! Ensures cross-cluster forwarding, NAT/masquerade, and policy hooks live
//! exclusively inside `inet orchestra_mesh`, never mutating Cilium or Calico
//! iptables/nftables chains.

use crate::error::MeshError;
use crate::provider_adapters::linux::interfaces::is_orchestra_mesh_interface;
use std::io::Write;
use std::process::{Command, Stdio};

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

/// Renders an atomic, idempotent `nft -f -` script that replaces only
/// `inet orchestra_mesh` (never touching Cilium or Calico tables).
pub fn render_atomic_mesh_nftables_script(tunnel_interface: &str) -> Result<String, MeshError> {
    let table_rules = render_mesh_nftables_rules(tunnel_interface)?;
    Ok(format!(
        "table inet {ORCHESTRA_NFT_TABLE}\n\
         delete table inet {ORCHESTRA_NFT_TABLE}\n\
         {table_rules}"
    ))
}

/// Applies Orchestra Mesh forwarding and NAT/masquerade rules in `inet orchestra_mesh`.
pub fn apply_mesh_nftables_rules(tunnel_interface: &str) -> Result<(), MeshError> {
    let script = render_atomic_mesh_nftables_script(tunnel_interface)?;
    let mut child = Command::new("nft")
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| MeshError::DataplaneError(format!("failed to invoke nft: {e}")))?;

    if let Some(stdin) = child.stdin.as_mut() {
        stdin
            .write_all(script.as_bytes())
            .map_err(|e| MeshError::DataplaneError(format!("failed to write nft script: {e}")))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| MeshError::DataplaneError(format!("failed waiting on nft: {e}")))?;
    if !output.status.success() {
        return Err(MeshError::DataplaneError(format!(
            "nft -f - failed for {ORCHESTRA_NFT_TABLE}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_atomic_mesh_nftables_script() {
        let script = render_atomic_mesh_nftables_script("orch-net0").unwrap();
        assert!(script.contains("table inet orchestra_mesh\n"));
        assert!(script.contains("delete table inet orchestra_mesh\n"));
        assert!(script.contains("type nat hook postrouting priority srcnat + 10; policy accept;"));
        assert!(script.contains("oifname \"orch-net0\" counter masquerade"));
        assert!(render_atomic_mesh_nftables_script("cilium_host").is_err());
    }
}
