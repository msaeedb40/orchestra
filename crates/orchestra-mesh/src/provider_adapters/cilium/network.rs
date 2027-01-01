//! Read-only Cilium network metadata discovery.

use crate::error::MeshError;
use crate::provider_adapters::cilium::detector::CILIUM_BPF_ROOT;
use crate::provider_adapters::linux::interfaces::{is_cilium_interface, list_interfaces};
use crate::provider_adapters::network_info::NetworkInfo;
use orchestra_core::network::CniPlugin;
use std::path::Path;

/// Infers Cilium's encapsulation mode read-only from discovered interface names.
pub fn infer_cilium_encapsulation_mode(
    interfaces: &[crate::provider_adapters::network_info::InterfaceInfo],
) -> Option<String> {
    if interfaces.iter().any(|i| i.name == "cilium_vxlan") {
        Some("vxlan".to_string())
    } else if interfaces.iter().any(|i| i.name == "cilium_geneve") {
        Some("geneve".to_string())
    } else if interfaces.iter().any(|i| i.name == "cilium_host") {
        Some("native".to_string())
    } else {
        None
    }
}

/// Collects read-only Cilium interface and BPF pin metadata without mutating any Cilium state.
pub fn discover_cilium_network_info() -> Result<NetworkInfo, MeshError> {
    let interfaces: Vec<_> = list_interfaces()?
        .into_iter()
        .filter(|iface| is_cilium_interface(&iface.name))
        .collect();

    let bpf_pin_root = Path::new(CILIUM_BPF_ROOT)
        .exists()
        .then(|| CILIUM_BPF_ROOT.to_string());
    let encapsulation_mode = infer_cilium_encapsulation_mode(&interfaces);

    Ok(NetworkInfo {
        provider: CniPlugin::Cilium,
        pod_cidrs: Vec::new(),
        service_cidr: None,
        interfaces,
        bpf_pin_root,
        encapsulation_mode,
    })
}
