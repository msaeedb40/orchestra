//! Compatibility validation for Calico + Orchestra Mesh coexistence.

use crate::provider_adapters::calico::detector::CALICO_BPF_ROOT;
use crate::provider_adapters::compatibility::{
    CompatibilityReport, CompatibilitySeverity, ORCHESTRA_MESH_BPF_ROOT,
    is_isolated_orchestra_bpf_path,
};
use crate::provider_adapters::linux::capabilities::probe_host_capabilities;
use orchestra_core::network::CniPlugin;

/// Validates that Orchestra Mesh runs independently alongside Calico without
/// mutating Calico eBPF programs, maps, or requiring Calico native mesh features.
pub fn validate_calico_compatibility() -> CompatibilityReport {
    let mut report = CompatibilityReport::compatible(CniPlugin::Calico);

    if !is_isolated_orchestra_bpf_path(ORCHESTRA_MESH_BPF_ROOT) {
        report.bpf_isolated = false;
        report.push_issue(
            CompatibilitySeverity::Error,
            "BPF_PATH_CONFLICT",
            format!(
                "Orchestra BPF root '{ORCHESTRA_MESH_BPF_ROOT}' overlaps with protected Calico path '{CALICO_BPF_ROOT}'"
            ),
        );
    }

    let host = probe_host_capabilities();
    if !host.bpf_fs_mounted {
        report.push_issue(
            CompatibilitySeverity::Warning,
            "BPF_FS_NOT_MOUNTED",
            "bpffs is not mounted at /sys/fs/bpf; eBPF pinning requires bpffs on the host",
        );
    }
    if !host.wireguard_supported {
        report.push_issue(
            CompatibilitySeverity::Warning,
            "WIREGUARD_NOT_DETECTED",
            "Kernel WireGuard module/support not detected in /sys/module/wireguard or /proc/net",
        );
    }

    report.push_issue(
        CompatibilitySeverity::Info,
        "CALICO_NATIVE_MESH_NOT_REQUIRED",
        "Orchestra Mesh operates independently of Calico native multi-cluster networking and leaves Calico BPF maps untouched",
    );

    report
}

/// Rejects running Orchestra Mesh BGP on Calico's standard BGP port (179).
pub fn validate_calico_bgp_port(orchestra_bgp_port: u16) -> Result<(), String> {
    if orchestra_bgp_port == 179 {
        return Err(
            "Orchestra Mesh BGP port 179 collides with Calico's default BGP port; use a dedicated port (e.g. 1790)".to_string(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calico_bgp_port_collision_guard() {
        assert!(validate_calico_bgp_port(179).is_err());
        assert!(validate_calico_bgp_port(1790).is_ok());
    }
}
