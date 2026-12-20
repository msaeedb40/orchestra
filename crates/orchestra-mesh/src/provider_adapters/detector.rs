//! CNI provider auto-detection across Cilium and Calico.

use crate::provider_adapters::calico::CalicoAdapter;
use crate::provider_adapters::cilium::CiliumAdapter;
use crate::provider_adapters::interface::CniProviderAdapter;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};

/// Result of probing the host for installed CNI providers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CniDetectionResult {
    pub detected: Option<CniPlugin>,
    pub candidates: Vec<CniPlugin>,
}

/// Detects the installed CNI provider using the registered read-only adapters.
pub fn detect_provider() -> CniDetectionResult {
    let mut candidates = Vec::new();

    if CiliumAdapter::new().detect() {
        candidates.push(CniPlugin::Cilium);
    }
    if CalicoAdapter::new().detect() {
        candidates.push(CniPlugin::Calico);
    }

    let detected = candidates.first().copied();
    CniDetectionResult {
        detected,
        candidates,
    }
}

/// Returns a boxed provider-neutral adapter for the requested CNI plugin.
pub fn detect_provider_with_adapter(
    preferred: Option<CniPlugin>,
) -> Option<Box<dyn CniProviderAdapter>> {
    match preferred {
        Some(CniPlugin::Cilium) => Some(Box::new(CiliumAdapter::new())),
        Some(CniPlugin::Calico) => Some(Box::new(CalicoAdapter::new())),
        None => match detect_provider().detected {
            Some(CniPlugin::Cilium) => Some(Box::new(CiliumAdapter::new())),
            Some(CniPlugin::Calico) => Some(Box::new(CalicoAdapter::new())),
            None => None,
        },
    }
}
