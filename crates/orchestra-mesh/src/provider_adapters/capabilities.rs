//! Networking capabilities reported by CNI providers and the Linux host kernel.

use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};

/// Capabilities exposed by a local CNI provider (read-only metadata).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub provider: CniPlugin,
    /// Whether the provider is running an eBPF dataplane.
    pub ebpf_dataplane: bool,
    /// Whether the provider exposes a dedicated BPF filesystem path.
    pub bpf_fs_path: Option<String>,
    /// Whether the provider supports direct/native routing between pods/nodes.
    pub native_routing: bool,
    /// Whether the provider runs encapsulated pod networking (VXLAN/Geneve/IPIP).
    pub encapsulation: bool,
    /// Always false for Orchestra Mesh: we never rely on provider-native mesh.
    pub requires_provider_mesh: bool,
}

/// Capabilities probed from the local Linux host kernel for Orchestra Mesh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostKernelCapabilities {
    pub kernel_release: String,
    pub bpf_fs_mounted: bool,
    pub orchestra_bpf_root: String,
    pub wireguard_supported: bool,
    pub netlink_available: bool,
}
