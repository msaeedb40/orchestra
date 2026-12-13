//! Standard CNI and cluster addon manifest templates.

use orchestra_core::cluster::ClusterSpec;
use orchestra_core::network::CniPlugin;

/// Generates standard CNI plugin manifest based on cluster specification.
/// Cilium is installed via Helm with `kubeProxyReplacement=true`; Calico is installed externally.
pub fn generate_cni_manifest(spec: &ClusterSpec) -> Option<String> {
    match spec.cni_plugin {
        CniPlugin::Calico | CniPlugin::Cilium => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cni_manifest_generation() {
        let mut spec = ClusterSpec::new("dev", "v1.37.1");
        spec.cni_plugin = CniPlugin::Cilium;
        assert!(generate_cni_manifest(&spec).is_none());

        spec.cni_plugin = CniPlugin::Calico;
        assert!(generate_cni_manifest(&spec).is_none());
    }
}
