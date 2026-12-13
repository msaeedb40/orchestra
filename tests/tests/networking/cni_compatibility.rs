//! Networking compatibility tests for CNIs and eBPF mode coordination.

use orchestra_core::cluster::{CniPlugin, ServiceProxyMode};
use orchestra_network::cni::CniCoordinator;

#[test]
fn test_cni_ebpf_compatibility_matrix() {
    // 1. Cilium + None (kubeProxyReplacement=true, kubeProxyMode=none): Valid
    assert!(
        CniCoordinator::validate_compatibility(CniPlugin::Cilium, ServiceProxyMode::None).is_ok()
    );

    // 2. Cilium + Orchestra eBPF: Conflict (Cilium uses native TC/XDP)
    let cilium_conflict =
        CniCoordinator::validate_compatibility(CniPlugin::Cilium, ServiceProxyMode::Orchestra);
    assert!(cilium_conflict.is_err());

    // 3. Cilium + Cni: Valid
    assert!(
        CniCoordinator::validate_compatibility(CniPlugin::Cilium, ServiceProxyMode::Cni).is_ok()
    );

    // 4. Calico + Orchestra eBPF / None: Valid
    assert!(
        CniCoordinator::validate_compatibility(CniPlugin::Calico, ServiceProxyMode::Orchestra)
            .is_ok()
    );
    assert!(
        CniCoordinator::validate_compatibility(CniPlugin::Calico, ServiceProxyMode::None).is_ok()
    );
}
