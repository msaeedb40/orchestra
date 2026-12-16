//! CNI plugin coordination and Service proxy mode management.

use orchestra_core::network::{CniPlugin, ServiceProxyMode};

/// CNI configuration and binary directory layout for a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CniPaths {
    pub conf_dir: &'static str,
    pub bin_dir: &'static str,
}

/// Manages CNI capabilities and proxy mode coexistence rules.
pub struct CniCoordinator;

impl CniCoordinator {
    /// Returns the CNI configuration and binary paths for the given provider.
    pub fn cni_paths(cni: CniPlugin) -> CniPaths {
        match cni {
            CniPlugin::Cilium => CniPaths {
                conf_dir: "/etc/cni/net.d/",
                bin_dir: "/opt/cni/bin/",
            },
            CniPlugin::Calico => CniPaths {
                conf_dir: "/etc/calico-cni/net.d/",
                bin_dir: "/opt/calic-cni/bin/",
            },
        }
    }

    /// Returns whether the given CNI is the default primary provider.
    pub fn is_primary_provider(cni: CniPlugin) -> bool {
        matches!(cni, CniPlugin::Cilium)
    }

    /// Enforces mutual exclusion: only one primary CNI can be active per cluster.
    pub fn validate_single_primary_cni(active_cnis: &[CniPlugin]) -> Result<(), String> {
        if active_cnis.len() > 1 {
            return Err(format!(
                "Only one primary CNI can be active per cluster, found {} ({:?})",
                active_cnis.len(),
                active_cnis
            ));
        }
        Ok(())
    }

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

    #[test]
    fn test_cni_paths_and_mutual_exclusion() {
        let cilium_paths = CniCoordinator::cni_paths(CniPlugin::Cilium);
        assert_eq!(cilium_paths.conf_dir, "/etc/cni/net.d/");
        assert_eq!(cilium_paths.bin_dir, "/opt/cni/bin/");
        assert!(CniCoordinator::is_primary_provider(CniPlugin::Cilium));

        let calico_paths = CniCoordinator::cni_paths(CniPlugin::Calico);
        assert_eq!(calico_paths.conf_dir, "/etc/calico-cni/net.d/");
        assert_eq!(calico_paths.bin_dir, "/opt/calic-cni/bin/");
        assert!(!CniCoordinator::is_primary_provider(CniPlugin::Calico));

        assert!(CniCoordinator::validate_single_primary_cni(&[CniPlugin::Cilium]).is_ok());
        assert!(
            CniCoordinator::validate_single_primary_cni(&[CniPlugin::Cilium, CniPlugin::Calico])
                .is_err()
        );
    }
}
