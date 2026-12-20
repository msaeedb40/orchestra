//! Compatibility validation for Cilium + Orchestra Mesh coexistence.

use crate::provider_adapters::cilium::detector::CILIUM_BPF_ROOT;
use crate::provider_adapters::compatibility::{
    CompatibilityReport, CompatibilitySeverity, ORCHESTRA_MESH_BPF_ROOT,
    is_isolated_orchestra_bpf_path,
};
use crate::provider_adapters::linux::capabilities::probe_host_capabilities;
use orchestra_core::network::CniPlugin;

/// Validates that Orchestra Mesh runs independently alongside Cilium without
/// mutating Cilium eBPF programs, maps, or requiring Cilium Cluster Mesh.
pub fn validate_cilium_compatibility() -> CompatibilityReport {
    let mut report = CompatibilityReport::compatible(CniPlugin::Cilium);

    if !is_isolated_orchestra_bpf_path(ORCHESTRA_MESH_BPF_ROOT) {
        report.bpf_isolated = false;
        report.push_issue(
            CompatibilitySeverity::Error,
            "BPF_PATH_CONFLICT",
            format!(
                "Orchestra BPF root '{ORCHESTRA_MESH_BPF_ROOT}' overlaps with protected Cilium path '{CILIUM_BPF_ROOT}'"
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
        "CILIUM_CLUSTER_MESH_NOT_REQUIRED",
        "Orchestra Mesh operates independently of Cilium Cluster Mesh and leaves Cilium BPF maps untouched",
    );

    report
}
