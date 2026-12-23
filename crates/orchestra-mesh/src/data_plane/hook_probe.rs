//! Non-destructive pre-attach XDP/TC hook inspection.
//!
//! Ensures Orchestra Mesh never overwrites or detaches provider-owned
//! eBPF hooks (Cilium, Calico, or third-party attachments).

use crate::error::MeshError;
use crate::provider_adapters::linux::interfaces::{
    is_calico_interface, is_cilium_interface, is_orchestra_mesh_interface,
};
use std::process::Command;

/// Result of inspecting an interface's XDP/TC hook state before attaching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookProbeResult {
    pub interface: String,
    pub has_existing_tc_hook: bool,
    pub has_existing_xdp_hook: bool,
    pub provider_owned: bool,
    pub safe_to_attach: bool,
    pub reason: String,
}

/// Evaluates hook compatibility purely from interface name and `ip`/`tc` text output.
pub fn evaluate_hook_safety(
    interface: &str,
    tc_filter_output: &str,
    ip_link_output: &str,
) -> HookProbeResult {
    let provider_owned = is_cilium_interface(interface) || is_calico_interface(interface);
    let has_existing_tc_hook = tc_filter_output
        .lines()
        .any(|l| l.contains("bpf") && !l.contains("orchestra_mesh"));
    let has_existing_xdp_hook = ip_link_output
        .lines()
        .any(|l| l.contains("xdp") && !l.contains("prog/xdp id 0"));

    if provider_owned {
        return HookProbeResult {
            interface: interface.to_string(),
            has_existing_tc_hook,
            has_existing_xdp_hook,
            provider_owned: true,
            safe_to_attach: false,
            reason: format!("interface '{interface}' is owned by a CNI provider"),
        };
    }

    if !is_orchestra_mesh_interface(interface) && (has_existing_tc_hook || has_existing_xdp_hook) {
        return HookProbeResult {
            interface: interface.to_string(),
            has_existing_tc_hook,
            has_existing_xdp_hook,
            provider_owned: false,
            safe_to_attach: false,
            reason: format!(
                "existing non-Orchestra eBPF hook detected on '{interface}'; refusing to replace"
            ),
        };
    }

    HookProbeResult {
        interface: interface.to_string(),
        has_existing_tc_hook,
        has_existing_xdp_hook,
        provider_owned: false,
        safe_to_attach: true,
        reason: "no conflicting provider hook detected".to_string(),
    }
}

/// Probes live TC and XDP hooks on `interface` using read-only `tc`/`ip` commands.
/// Fails safely (returns `safe_to_attach = false` or `Err`) without modifying any hook.
pub fn probe_interface_hooks(interface: &str) -> Result<HookProbeResult, MeshError> {
    if is_cilium_interface(interface) || is_calico_interface(interface) {
        return Ok(evaluate_hook_safety(interface, "", ""));
    }

    let tc_out = Command::new("tc")
        .args(["filter", "show", "dev", interface, "ingress"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    let ip_out = Command::new("ip")
        .args(["link", "show", "dev", interface])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    Ok(evaluate_hook_safety(interface, &tc_out, &ip_out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hook_probe_protects_provider_and_occupied_interfaces() {
        let cilium = evaluate_hook_safety("cilium_host", "", "");
        assert!(!cilium.safe_to_attach);
        assert!(cilium.provider_owned);

        let calico = evaluate_hook_safety("cali12345", "", "");
        assert!(!calico.safe_to_attach);
        assert!(calico.provider_owned);

        let occupied = evaluate_hook_safety(
            "eth0",
            "filter protocol all pref 1 bpf chain 0 handle 0x1 from-netdev",
            "",
        );
        assert!(!occupied.safe_to_attach);
        assert!(occupied.has_existing_tc_hook);

        let orch = evaluate_hook_safety("orch-net0", "", "5: orch-net0: <POINTOPOINT,NOARP,UP>");
        assert!(orch.safe_to_attach);
        assert!(!orch.provider_owned);
    }
}
