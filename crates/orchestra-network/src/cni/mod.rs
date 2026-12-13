//! CNI plugin coordination and Service proxy mode management.

use orchestra_core::network::{CniPlugin, ServiceProxyMode};

/// Manages CNI capabilities and proxy mode coexistence rules.
pub struct CniCoordinator;

impl CniCoordinator {
    /// Determines whether Orchestra's eBPF service proxy should be loaded for the cluster.
    pub fn should_load_orchestra_dataplane(mode: ServiceProxyMode) -> bool {
        matches!(mode, ServiceProxyMode::Orchestra)
    }

    /// Validates compatibility between chosen CNI and Service proxy mode.
    /// Cilium with internal kubeProxyReplacement=true conflicts with orchestra-proxy mode.
    pub fn validate_compatibility(cni: CniPlugin, proxy: ServiceProxyMode) -> Result<(), String> {
        if cni == CniPlugin::Cilium && proxy == ServiceProxyMode::Orchestra {
            return Err(
                "Cilium native eBPF dataplane (kubeProxyReplacement=true) conflicts with Orchestra eBPF service proxy. \
                 Please use 'none' or 'cni' mode when running Cilium."
                    .to_string(),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cni_compatibility_validation() {
        assert!(
            CniCoordinator::validate_compatibility(CniPlugin::Cilium, ServiceProxyMode::None)
                .is_ok()
        );
        assert!(
            CniCoordinator::validate_compatibility(CniPlugin::Cilium, ServiceProxyMode::Cni)
                .is_ok()
        );
        assert!(
            CniCoordinator::validate_compatibility(CniPlugin::Calico, ServiceProxyMode::Orchestra)
                .is_ok()
        );
        assert!(
            CniCoordinator::validate_compatibility(CniPlugin::Cilium, ServiceProxyMode::Orchestra)
                .is_err()
        );
    }
}
