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
    /// True when more than one CNI provider was detected (fail safe: `detected` is `None`).
    #[serde(default)]
    pub ambiguous: bool,
}

impl CniDetectionResult {
    /// Returns true if conflicting multi-CNI artifacts were detected.
    pub fn has_conflict(&self) -> bool {
        self.ambiguous || self.candidates.len() > 1
    }
}

/// Resolves deterministic CNI detection from boolean probe results.
///
/// Fails safe by setting `detected = None` and `ambiguous = true` if both
/// Cilium and Calico artifacts are simultaneously present.
pub fn resolve_detection(cilium_present: bool, calico_present: bool) -> CniDetectionResult {
    let mut candidates = Vec::new();
    if cilium_present {
        candidates.push(CniPlugin::Cilium);
    }
    if calico_present {
        candidates.push(CniPlugin::Calico);
    }
    let ambiguous = candidates.len() > 1;
    let detected = if candidates.len() == 1 {
        Some(candidates[0])
    } else {
        None
    };
    CniDetectionResult {
        detected,
        candidates,
        ambiguous,
    }
}

/// Detects the installed CNI provider using the registered read-only adapters.
pub fn detect_provider() -> CniDetectionResult {
    resolve_detection(CiliumAdapter::new().detect(), CalicoAdapter::new().detect())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_detection_handles_single_none_and_multi_cni() {
        let none = resolve_detection(false, false);
        assert_eq!(none.detected, None);
        assert!(!none.ambiguous);
        assert!(!none.has_conflict());

        let cilium = resolve_detection(true, false);
        assert_eq!(cilium.detected, Some(CniPlugin::Cilium));
        assert!(!cilium.has_conflict());

        let calico = resolve_detection(false, true);
        assert_eq!(calico.detected, Some(CniPlugin::Calico));
        assert!(!calico.has_conflict());

        let both = resolve_detection(true, true);
        assert_eq!(both.detected, None);
        assert!(both.ambiguous);
        assert!(both.has_conflict());
        assert_eq!(both.candidates, vec![CniPlugin::Cilium, CniPlugin::Calico]);
    }
}
