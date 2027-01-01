//! Read-only Calico network metadata discovery.

use crate::error::MeshError;
use crate::provider_adapters::calico::detector::CALICO_BPF_ROOT;
use crate::provider_adapters::linux::interfaces::{is_calico_interface, list_interfaces};
use crate::provider_adapters::network_info::NetworkInfo;
use orchestra_core::network::CniPlugin;
use std::path::Path;

/// Infers Calico's encapsulation mode read-only from discovered interface names.
pub fn infer_calico_encapsulation_mode(
    interfaces: &[crate::provider_adapters::network_info::InterfaceInfo],
) -> Option<String> {
    if interfaces.iter().any(|i| i.name == "vxlan.calico") {
        Some("vxlan".to_string())
    } else if interfaces.iter().any(|i| i.name == "tunl0") {
        Some("ipip".to_string())
    } else if interfaces.iter().any(|i| i.name.starts_with("cali")) {
        Some("native".to_string())
    } else {
        None
    }
}

/// Collects read-only Calico interface and BPF pin metadata without mutating any Calico state.
pub fn discover_calico_network_info() -> Result<NetworkInfo, MeshError> {
    let interfaces: Vec<_> = list_interfaces()?
        .into_iter()
        .filter(|iface| is_calico_interface(&iface.name))
        .collect();

    let bpf_pin_root = Path::new(CALICO_BPF_ROOT)
        .exists()
        .then(|| CALICO_BPF_ROOT.to_string());
    let encapsulation_mode = infer_calico_encapsulation_mode(&interfaces);

    Ok(NetworkInfo {
        provider: CniPlugin::Calico,
        pod_cidrs: Vec::new(),
        service_cidr: None,
        interfaces,
        bpf_pin_root,
        encapsulation_mode,
    })
}
