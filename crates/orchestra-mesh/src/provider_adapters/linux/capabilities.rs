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

/// Linux reverse-path filtering (`rp_filter`) mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RpFilterMode {
    Disabled,
    Strict,
    Loose,
    Unknown,
}

impl RpFilterMode {
    pub fn from_sysctl_value(val: &str) -> Self {
        match val.trim() {
            "0" => Self::Disabled,
            "1" => Self::Strict,
            "2" => Self::Loose,
            _ => Self::Unknown,
        }
    }

    /// Returns true if asymmetric cross-cluster return paths are permitted.
    pub fn allows_asymmetric(self) -> bool {
        matches!(self, Self::Disabled | Self::Loose)
    }
}

/// Reads `/proc/sys/net/ipv4/conf/<interface>/rp_filter`.
pub fn read_rp_filter(interface: &str) -> RpFilterMode {
    if interface.is_empty() || interface.contains('/') || interface.contains("..") {
        return RpFilterMode::Unknown;
    }
    let path = format!("/proc/sys/net/ipv4/conf/{interface}/rp_filter");
    fs::read_to_string(path)
        .map(|s| RpFilterMode::from_sysctl_value(&s))
        .unwrap_or(RpFilterMode::Unknown)
}

/// Result of checking WireGuard tunnel MTU headroom against an underlay MTU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MtuPreflight {
    pub underlay_mtu: u16,
    pub tunnel_mtu: u16,
    pub recommended_mtu: u16,
    pub sufficient_headroom: bool,
}

/// Checks whether `tunnel_mtu` leaves sufficient headroom inside `underlay_mtu`
/// for WireGuard encapsulation (80 bytes conservative overhead).
pub fn preflight_tunnel_mtu(underlay_mtu: u16, tunnel_mtu: u16) -> MtuPreflight {
    let recommended_mtu = crate::tunnel::wireguard::recommended_tunnel_mtu(underlay_mtu);
    MtuPreflight {
        underlay_mtu,
        tunnel_mtu,
        recommended_mtu,
        sufficient_headroom: tunnel_mtu <= recommended_mtu,
    }
}

/// Validates that core host capabilities required for Orchestra Mesh networking
/// (Netlink and kernel WireGuard) are available, returning typed errors otherwise.
pub fn require_wireguard_and_netlink(
    caps: &HostKernelCapabilities,
) -> Result<(), crate::error::MeshError> {
    if !caps.netlink_available {
        return Err(crate::error::MeshError::MissingKernelCapability {
            capability: "NETLINK_ROUTE".to_string(),
            reason: "unable to open AF_NETLINK socket (check CAP_NET_ADMIN)".to_string(),
        });
    }
    if !caps.wireguard_supported {
        return Err(crate::error::MeshError::MissingKernelCapability {
            capability: "wireguard".to_string(),
            reason: "kernel WireGuard support not detected in /sys/module/wireguard or /proc/net"
                .to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_require_wireguard_and_netlink_reports_typed_error() {
        let mut caps = HostKernelCapabilities {
            kernel_release: "6.8.0".to_string(),
            bpf_fs_mounted: true,
            orchestra_bpf_root: ORCHESTRA_MESH_BPF_ROOT.to_string(),
            wireguard_supported: false,
            netlink_available: true,
        };
        assert!(matches!(
            require_wireguard_and_netlink(&caps),
            Err(crate::error::MeshError::MissingKernelCapability { capability, .. })
                if capability == "wireguard"
        ));
        caps.wireguard_supported = true;
        assert!(require_wireguard_and_netlink(&caps).is_ok());

        caps.netlink_available = false;
        assert!(matches!(
            require_wireguard_and_netlink(&caps),
            Err(crate::error::MeshError::MissingKernelCapability { capability, .. })
                if capability == "NETLINK_ROUTE"
        ));
    }

    #[test]
    fn test_rp_filter_mode_and_mtu_preflight() {
        assert!(RpFilterMode::from_sysctl_value("0").allows_asymmetric());
        assert!(!RpFilterMode::from_sysctl_value("1").allows_asymmetric());
        assert!(RpFilterMode::from_sysctl_value("2").allows_asymmetric());
        assert_eq!(RpFilterMode::from_sysctl_value("x"), RpFilterMode::Unknown);

        // Cilium underlay MTU 1450 -> recommended WireGuard MTU 1370.
        let ok = preflight_tunnel_mtu(1450, 1370);
        assert!(ok.sufficient_headroom);
        assert_eq!(ok.recommended_mtu, 1370);

        let too_big = preflight_tunnel_mtu(1450, 1420);
        assert!(!too_big.sufficient_headroom);
    }
}
