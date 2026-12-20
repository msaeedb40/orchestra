//! Cilium implementation of the provider-neutral `CniProviderAdapter` trait.

use crate::error::MeshError;
use crate::provider_adapters::capabilities::ProviderCapabilities;
use crate::provider_adapters::cilium::detector::{CILIUM_BPF_ROOT, is_cilium_installed};
use crate::provider_adapters::cilium::network::discover_cilium_network_info;
use crate::provider_adapters::cilium::validation::validate_cilium_compatibility;
use crate::provider_adapters::compatibility::CompatibilityReport;
use crate::provider_adapters::interface::CniProviderAdapter;
use crate::provider_adapters::network_info::NetworkInfo;
use orchestra_core::network::CniPlugin;
use std::path::Path;

/// Read-only adapter for clusters running Cilium.
#[derive(Debug, Clone, Default)]
pub struct CiliumAdapter;

impl CiliumAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl CniProviderAdapter for CiliumAdapter {
    fn provider(&self) -> CniPlugin {
        CniPlugin::Cilium
    }

    fn name(&self) -> &'static str {
        "cilium"
    }

    fn detect(&self) -> bool {
        is_cilium_installed()
    }

    fn capabilities(&self) -> Result<ProviderCapabilities, MeshError> {
        let bpf_present = Path::new(CILIUM_BPF_ROOT).exists();
        Ok(ProviderCapabilities {
            provider: CniPlugin::Cilium,
            ebpf_dataplane: bpf_present,
            bpf_fs_path: bpf_present.then(|| CILIUM_BPF_ROOT.to_string()),
            native_routing: true,
            encapsulation: true,
            requires_provider_mesh: false,
        })
    }

    fn network_info(&self) -> Result<NetworkInfo, MeshError> {
        discover_cilium_network_info()
    }

    fn validate_compatibility(&self) -> Result<CompatibilityReport, MeshError> {
        Ok(validate_cilium_compatibility())
    }
}
