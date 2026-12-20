//! Calico implementation of the provider-neutral `CniProviderAdapter` trait.

use crate::error::MeshError;
use crate::provider_adapters::calico::detector::{CALICO_BPF_ROOT, is_calico_installed};
use crate::provider_adapters::calico::network::discover_calico_network_info;
use crate::provider_adapters::calico::validation::validate_calico_compatibility;
use crate::provider_adapters::capabilities::ProviderCapabilities;
use crate::provider_adapters::compatibility::CompatibilityReport;
use crate::provider_adapters::interface::CniProviderAdapter;
use crate::provider_adapters::network_info::NetworkInfo;
use orchestra_core::network::CniPlugin;
use std::path::Path;

/// Read-only adapter for clusters running Calico.
#[derive(Debug, Clone, Default)]
pub struct CalicoAdapter;

impl CalicoAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl CniProviderAdapter for CalicoAdapter {
    fn provider(&self) -> CniPlugin {
        CniPlugin::Calico
    }

    fn name(&self) -> &'static str {
        "calico"
    }

    fn detect(&self) -> bool {
        is_calico_installed()
    }

    fn capabilities(&self) -> Result<ProviderCapabilities, MeshError> {
        let bpf_present = Path::new(CALICO_BPF_ROOT).exists();
        Ok(ProviderCapabilities {
            provider: CniPlugin::Calico,
            ebpf_dataplane: bpf_present,
            bpf_fs_path: bpf_present.then(|| CALICO_BPF_ROOT.to_string()),
            native_routing: true,
            encapsulation: true,
            requires_provider_mesh: false,
        })
    }

    fn network_info(&self) -> Result<NetworkInfo, MeshError> {
        discover_calico_network_info()
    }

    fn validate_compatibility(&self) -> Result<CompatibilityReport, MeshError> {
        Ok(validate_calico_compatibility())
    }
}
