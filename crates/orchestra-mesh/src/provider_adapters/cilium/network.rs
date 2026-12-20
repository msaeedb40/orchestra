//! Read-only Cilium network metadata discovery.

use crate::error::MeshError;
use crate::provider_adapters::cilium::detector::CILIUM_BPF_ROOT;
use crate::provider_adapters::linux::interfaces::{is_cilium_interface, list_interfaces};
use crate::provider_adapters::network_info::NetworkInfo;
use orchestra_core::network::CniPlugin;
use std::path::Path;

/// Collects read-only Cilium interface and BPF pin metadata without mutating any Cilium state.
pub fn discover_cilium_network_info() -> Result<NetworkInfo, MeshError> {
    let interfaces = list_interfaces()?
        .into_iter()
        .filter(|iface| is_cilium_interface(&iface.name))
        .collect();

    let bpf_pin_root = Path::new(CILIUM_BPF_ROOT)
        .exists()
        .then(|| CILIUM_BPF_ROOT.to_string());

    Ok(NetworkInfo {
        provider: CniPlugin::Cilium,
        pod_cidrs: Vec::new(),
        service_cidr: None,
        interfaces,
        bpf_pin_root,
        encapsulation_mode: None,
    })
}
