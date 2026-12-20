//! Host kernel capability probes for WireGuard, eBPF, and Linux Netlink.

use crate::provider_adapters::capabilities::HostKernelCapabilities;
use crate::provider_adapters::compatibility::ORCHESTRA_MESH_BPF_ROOT;
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::UdpSocket;
use std::path::Path;
use std::process::Command;

/// Result of verifying host readiness for WireGuard tunnels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireGuardPreflight {
    pub wireguard_supported: bool,
    pub udp_port: u16,
    pub udp_port_available: bool,
    pub wg_tool_available: bool,
}

impl WireGuardPreflight {
    /// Returns true if all requirements to bring up a WireGuard tunnel are satisfied.
    pub fn ready(&self) -> bool {
        self.wireguard_supported && self.udp_port_available && self.wg_tool_available
    }
}

/// Runs a non-destructive preflight check for WireGuard kernel support, UDP port
/// availability, and presence of the `wg` CLI utility.
pub fn preflight_wireguard(udp_port: u16) -> WireGuardPreflight {
    WireGuardPreflight {
        wireguard_supported: is_wireguard_supported(),
        udp_port,
        udp_port_available: check_udp_port_bindable(udp_port),
        wg_tool_available: is_wg_tool_available(),
    }
}

/// Returns true if the given UDP port can currently be bound on `0.0.0.0`.
pub fn check_udp_port_bindable(port: u16) -> bool {
    UdpSocket::bind(("0.0.0.0", port)).is_ok()
}

/// Returns true if `wg` from `wireguard-tools` is installed and executable.
pub fn is_wg_tool_available() -> bool {
    Command::new("wg")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Probes the local Linux kernel for features required by Orchestra Mesh.
pub fn probe_host_capabilities() -> HostKernelCapabilities {
    let kernel_release = fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    let bpf_fs_mounted = is_bpf_fs_mounted();
    let wireguard_supported = is_wireguard_supported();
    let netlink_available = is_netlink_available();

    HostKernelCapabilities {
        kernel_release,
        bpf_fs_mounted,
        orchestra_bpf_root: ORCHESTRA_MESH_BPF_ROOT.to_string(),
        wireguard_supported,
        netlink_available,
    }
}

/// Returns true if `bpffs` is mounted at `/sys/fs/bpf`.
pub fn is_bpf_fs_mounted() -> bool {
    if let Ok(mounts) = fs::read_to_string("/proc/mounts") {
        return mounts.lines().any(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            parts.len() >= 3 && parts[1] == "/sys/fs/bpf" && parts[2] == "bpf"
        });
    }
    Path::new("/sys/fs/bpf").exists()
}

/// Returns true if WireGuard kernel support is present on the host.
pub fn is_wireguard_supported() -> bool {
    Path::new("/sys/module/wireguard").exists() || Path::new("/proc/net/wireguard").exists()
}

/// Probes whether a Linux `NETLINK_ROUTE` socket can be opened on this host.
#[cfg(target_os = "linux")]
pub fn is_netlink_available() -> bool {
    // SAFETY: Opening and immediately closing an AF_NETLINK socket has no side effects.
    unsafe {
        let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW, libc::NETLINK_ROUTE);
        if fd >= 0 {
            libc::close(fd);
            true
        } else {
            false
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn is_netlink_available() -> bool {
    false
}
