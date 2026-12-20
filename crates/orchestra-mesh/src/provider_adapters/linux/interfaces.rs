//! Linux network interface inspection via `/sys/class/net`.

use crate::error::MeshError;
use crate::provider_adapters::network_info::InterfaceInfo;
use std::fs;
use std::path::Path;

/// Returns true if an interface name belongs to Cilium's local pod/tunnel dataplane.
pub fn is_cilium_interface(name: &str) -> bool {
    name.starts_with("cilium_") || name.starts_with("lxc")
}

/// Returns true if an interface name belongs to Calico's local pod/tunnel dataplane.
pub fn is_calico_interface(name: &str) -> bool {
    name.starts_with("cali") || name.starts_with("tunl") || name.starts_with("vxlan.calico")
}

/// Returns true if an interface name is owned by Orchestra Mesh.
pub fn is_orchestra_mesh_interface(name: &str) -> bool {
    name.starts_with("orch-")
}

/// Lists network interfaces on the local host by reading `/sys/class/net`.
pub fn list_interfaces() -> Result<Vec<InterfaceInfo>, MeshError> {
    let sys_net = Path::new("/sys/class/net");
    if !sys_net.exists() {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(sys_net)
        .map_err(|e| MeshError::ProviderError(format!("failed to read /sys/class/net: {e}")))?;

    let mut interfaces = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();

        let index = read_u32_file(&path.join("ifindex")).unwrap_or(0);
        let mtu = read_u32_file(&path.join("mtu")).unwrap_or(0);
        let operstate = fs::read_to_string(path.join("operstate")).unwrap_or_default();
        let is_up = matches!(operstate.trim(), "up" | "unknown");

        interfaces.push(InterfaceInfo {
            name,
            index,
            mtu,
            is_up,
            addresses: Vec::new(),
        });
    }

    interfaces.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(interfaces)
}

fn read_u32_file(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}
