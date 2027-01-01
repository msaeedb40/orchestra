//! Real WireGuard interface, peer lifecycle, and `wg dump` telemetry helpers.
//!
//! All commands invoke `ip` and `wg` directly with explicit argument arrays
//! (no shell interpolation) and are scoped strictly to Orchestra-owned
//! interfaces prefixed with `orch-`.

use crate::encryption::WireGuardPeerStats;
use crate::error::MeshError;
use crate::provider_adapters::linux::interfaces::is_orchestra_mesh_interface;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Returns `true` if `key` looks like a valid base64-encoded WireGuard public key.
pub fn is_valid_wireguard_key(key: &str) -> bool {
    key.len() == 44
        && key.ends_with('=')
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

/// Auto-detects a peer's WireGuard public key by querying its `GET /wireguard/pubkey`
/// HTTP endpoint on `peer_ip:port`.
pub fn fetch_peer_public_key(peer_ip: IpAddr, port: u16) -> Result<String, MeshError> {
    let addr = SocketAddr::new(peer_ip, port);
    let timeout = Duration::from_secs(2);
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| {
        MeshError::TunnelError(format!(
            "failed to connect to peer pubkey endpoint {addr}: {e}"
        ))
    })?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let req = format!(
        "GET /wireguard/pubkey HTTP/1.0\r\nHost: {peer_ip}:{port}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).map_err(|e| {
        MeshError::TunnelError(format!("failed to request pubkey from {addr}: {e}"))
    })?;

    let mut resp = Vec::with_capacity(512);
    stream
        .take(4096)
        .read_to_end(&mut resp)
        .map_err(|e| MeshError::TunnelError(format!("failed to read pubkey from {addr}: {e}")))?;

    let text = String::from_utf8_lossy(&resp);
    let (headers, body) = text.split_once("\r\n\r\n").ok_or_else(|| {
        MeshError::TunnelError(format!("malformed HTTP response from peer {addr}"))
    })?;
    let status_line = headers.lines().next().unwrap_or_default();
    if !status_line.contains(" 200 ") {
        return Err(MeshError::TunnelError(format!(
            "peer {addr} returned unexpected status '{status_line}'"
        )));
    }
    let key = body.trim().to_string();
    if !is_valid_wireguard_key(&key) {
        return Err(MeshError::TunnelError(format!(
            "peer {addr} returned invalid WireGuard public key '{key}'"
        )));
    }
    Ok(key)
}

/// Parameters for configuring a WireGuard peer on an Orchestra-owned interface.
#[derive(Debug, Clone)]
pub struct WireGuardPeerSpec {
    pub public_key: String,
    pub endpoint: SocketAddr,
    pub allowed_ips: Vec<String>,
    pub persistent_keepalive: Option<u16>,
}

/// Validates that an interface name belongs to Orchestra Mesh (`orch-*`)
/// so we never mutate Cilium, Calico, or host interfaces.
pub fn validate_orchestra_interface(interface: &str) -> Result<(), MeshError> {
    if !is_orchestra_mesh_interface(interface) {
        return Err(MeshError::TunnelError(format!(
            "refusing to manage non-Orchestra interface '{interface}' (must start with 'orch-')"
        )));
    }
    Ok(())
}

/// Creates an Orchestra-owned WireGuard interface, assigns MTU, and brings it up.
pub fn ensure_interface(
    interface: &str,
    listen_port: u16,
    private_key: &str,
    mtu: u16,
) -> Result<(), MeshError> {
    validate_orchestra_interface(interface)?;

    // Create interface if not present (ignore "already exists" errors from ip link add).
    let add_out = Command::new("ip")
        .args(["link", "add", "dev", interface, "type", "wireguard"])
        .output()
        .map_err(|e| MeshError::TunnelError(format!("failed to invoke ip link add: {e}")))?;
    if !add_out.status.success() {
        let stderr = String::from_utf8_lossy(&add_out.stderr);
        if !stderr.contains("File exists") {
            return Err(MeshError::TunnelError(format!(
                "ip link add dev {interface} failed: {}",
                stderr.trim()
            )));
        }
    }

    // Apply listen port and private key via stdin (avoids leaking key in process args).
    let mut wg_child = Command::new("wg")
        .args([
            "set",
            interface,
            "listen-port",
            &listen_port.to_string(),
            "private-key",
            "/dev/stdin",
        ])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| MeshError::TunnelError(format!("failed to invoke wg set: {e}")))?;
    if let Some(stdin) = wg_child.stdin.as_mut() {
        stdin
            .write_all(private_key.as_bytes())
            .map_err(|e| MeshError::TunnelError(format!("failed to write private key: {e}")))?;
    }
    let wg_out = wg_child
        .wait_with_output()
        .map_err(|e| MeshError::TunnelError(format!("failed waiting on wg set: {e}")))?;
    if !wg_out.status.success() {
        return Err(MeshError::TunnelError(format!(
            "wg set {interface} failed: {}",
            String::from_utf8_lossy(&wg_out.stderr).trim()
        )));
    }

    // Set MTU and bring link up.
    run_ip(&["link", "set", "dev", interface, "mtu", &mtu.to_string()])?;
    run_ip(&["link", "set", "dev", interface, "up"])?;
    Ok(())
}

/// Adds or updates a peer on an Orchestra-owned WireGuard interface.
pub fn configure_peer(interface: &str, peer: &WireGuardPeerSpec) -> Result<(), MeshError> {
    validate_orchestra_interface(interface)?;
    validate_no_endpoint_recursion(peer.endpoint.ip(), &peer.allowed_ips)?;
    let allowed = peer.allowed_ips.join(",");
    let endpoint = peer.endpoint.to_string();
    let keepalive = peer.persistent_keepalive.unwrap_or(25).to_string();

    let out = Command::new("wg")
        .args([
            "set",
            interface,
            "peer",
            &peer.public_key,
            "endpoint",
            &endpoint,
            "allowed-ips",
            &allowed,
            "persistent-keepalive",
            &keepalive,
        ])
        .output()
        .map_err(|e| MeshError::TunnelError(format!("failed to invoke wg set peer: {e}")))?;
    if !out.status.success() {
        return Err(MeshError::TunnelError(format!(
            "wg set peer failed on {interface}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// Conservative WireGuard encapsulation overhead in bytes (IPv6 outer header worst case).
pub const WIREGUARD_MTU_OVERHEAD: u16 = 80;

/// Minimum recommended IPv4 WireGuard tunnel MTU.
pub const MIN_WIREGUARD_MTU: u16 = 1280;

/// Computes a safe WireGuard tunnel MTU given the underlay interface MTU.
pub fn recommended_tunnel_mtu(underlay_mtu: u16) -> u16 {
    underlay_mtu
        .saturating_sub(WIREGUARD_MTU_OVERHEAD)
        .max(MIN_WIREGUARD_MTU)
}

/// Performs a zero-downtime peer key rotation on an Orchestra-owned interface.
///
/// Installs `new_peer` before removing `old_public_key` (if different). If adding the
/// new peer fails, the existing peer key remains untouched.
pub fn rotate_peer_key(
    interface: &str,
    old_public_key: &str,
    new_peer: &WireGuardPeerSpec,
) -> Result<(), MeshError> {
    validate_orchestra_interface(interface)?;
    configure_peer(interface, new_peer)?;
    if old_public_key != new_peer.public_key {
        remove_peer(interface, old_public_key)?;
    }
    Ok(())
}

/// Removes a peer from an Orchestra-owned WireGuard interface.
pub fn remove_peer(interface: &str, public_key: &str) -> Result<(), MeshError> {
    validate_orchestra_interface(interface)?;
    let out = Command::new("wg")
        .args(["set", interface, "peer", public_key, "remove"])
        .output()
        .map_err(|e| MeshError::TunnelError(format!("failed to invoke wg remove peer: {e}")))?;
    if !out.status.success() {
        return Err(MeshError::TunnelError(format!(
            "wg remove peer failed on {interface}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// Deletes an Orchestra-owned WireGuard interface.
pub fn delete_interface(interface: &str) -> Result<(), MeshError> {
    validate_orchestra_interface(interface)?;
    run_ip(&["link", "delete", "dev", interface])
}

/// Reads live peer telemetry via `wg show <interface> dump`.
pub fn read_peer_stats(interface: &str) -> Result<Vec<WireGuardPeerStats>, MeshError> {
    validate_orchestra_interface(interface)?;
    let out = Command::new("wg")
        .args(["show", interface, "dump"])
        .output()
        .map_err(|e| MeshError::TunnelError(format!("failed to invoke wg show dump: {e}")))?;
    if !out.status.success() {
        return Err(MeshError::TunnelError(format!(
            "wg show {interface} dump failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(parse_wg_dump(&String::from_utf8_lossy(&out.stdout)))
}

/// Parses `wg show <iface> dump` output into peer telemetry entries.
///
/// The first line is the interface header (4 fields); each subsequent line is a peer:
/// `<public_key> <preshared_key> <endpoint> <allowed_ips> <latest_handshake> <rx_bytes> <tx_bytes> <keepalive>`
pub fn parse_wg_dump(output: &str) -> Vec<WireGuardPeerStats> {
    let mut peers = Vec::new();
    for line in output.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 8 {
            continue;
        }
        let endpoint = (cols[2] != "(none)").then(|| cols[2].to_string());
        let allowed_ips = if cols[3] == "(none)" || cols[3].is_empty() {
            Vec::new()
        } else {
            cols[3].split(',').map(|s| s.trim().to_string()).collect()
        };
        let last_handshake_epoch = cols[4].parse::<u64>().unwrap_or(0);
        let rx_bytes = cols[5].parse::<u64>().unwrap_or(0);
        let tx_bytes = cols[6].parse::<u64>().unwrap_or(0);
        let persistent_keepalive = if cols[7] == "off" {
            None
        } else {
            cols[7].parse::<u16>().ok()
        };

        peers.push(WireGuardPeerStats {
            public_key: cols[0].to_string(),
            endpoint,
            allowed_ips,
            last_handshake_epoch,
            rx_bytes,
            tx_bytes,
            persistent_keepalive,
        });
    }
    peers
}

fn run_ip(args: &[&str]) -> Result<(), MeshError> {
    let out = Command::new("ip")
        .args(args)
        .output()
        .map_err(|e| MeshError::TunnelError(format!("failed to invoke ip {args:?}: {e}")))?;
    if !out.status.success() {
        return Err(MeshError::TunnelError(format!(
            "ip {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// Computes a safe WireGuard tunnel MTU from the underlay interface MTU.
///
/// Accounts for IPv4 (60B) or IPv6 (80B) WireGuard encapsulation overhead.
pub fn compute_tunnel_mtu(underlay_mtu: u16, is_ipv6_underlay: bool) -> Result<u16, MeshError> {
    let overhead: u16 = if is_ipv6_underlay { 80 } else { 60 };
    let min_mtu: u16 = if is_ipv6_underlay { 1280 } else { 576 };
    let tunnel_mtu = underlay_mtu.saturating_sub(overhead);
    if tunnel_mtu < min_mtu {
        return Err(MeshError::TunnelError(format!(
            "underlay MTU {underlay_mtu} yields invalid WireGuard MTU {tunnel_mtu} (minimum {min_mtu})"
        )));
    }
    Ok(tunnel_mtu)
}

/// Computes a safe WireGuard tunnel MTU accounting for both WireGuard overhead
/// and optional inner CNI encapsulation overhead (`vxlan`, `geneve`, `ipip`, `native`).
pub fn compute_tunnel_mtu_with_encap(
    underlay_mtu: u16,
    is_ipv6_underlay: bool,
    cni_encap_mode: Option<&str>,
) -> Result<u16, MeshError> {
    let encap_overhead: u16 = match cni_encap_mode
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("vxlan") => 50,
        Some("geneve") => 58,
        Some("ipip") => 20,
        Some("native") | None => 0,
        Some(other) => {
            return Err(MeshError::TunnelError(format!(
                "unsupported CNI encapsulation mode '{other}' for MTU calculation"
            )));
        }
    };
    let effective_underlay = underlay_mtu.saturating_sub(encap_overhead);
    compute_tunnel_mtu(effective_underlay, is_ipv6_underlay)
}

/// Rejects `AllowedIPs` entries that capture the peer's own underlay endpoint IP
/// (which would cause tunnel routing recursion).
pub fn validate_no_endpoint_recursion(
    endpoint_ip: IpAddr,
    allowed_ips: &[String],
) -> Result<(), MeshError> {
    for raw in allowed_ips {
        let net: ipnet::IpNet = raw
            .parse()
            .map_err(|e| MeshError::TunnelError(format!("invalid AllowedIPs CIDR '{raw}': {e}")))?;
        if net.contains(&endpoint_ip) {
            return Err(MeshError::TunnelError(format!(
                "AllowedIPs entry '{net}' captures peer underlay endpoint {endpoint_ip} (route recursion)"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn test_compute_tunnel_mtu_ipv4_and_ipv6() {
        assert_eq!(compute_tunnel_mtu(1500, false).unwrap(), 1440);
        assert_eq!(compute_tunnel_mtu(1500, true).unwrap(), 1420);
        assert!(compute_tunnel_mtu(600, false).is_err());
        assert!(compute_tunnel_mtu(1300, true).is_err());

        assert_eq!(
            compute_tunnel_mtu_with_encap(1500, false, Some("vxlan")).unwrap(),
            1390
        );
        assert_eq!(
            compute_tunnel_mtu_with_encap(1500, false, Some("geneve")).unwrap(),
            1382
        );
        assert_eq!(
            compute_tunnel_mtu_with_encap(1500, false, Some("ipip")).unwrap(),
            1420
        );
        assert_eq!(
            compute_tunnel_mtu_with_encap(1500, false, Some("native")).unwrap(),
            1440
        );
        assert!(compute_tunnel_mtu_with_encap(1500, false, Some("unknown")).is_err());
    }

    #[test]
    fn test_validate_no_endpoint_recursion_dual_stack() {
        let v4_ep = IpAddr::V4(Ipv4Addr::new(172, 19, 0, 2));
        assert!(validate_no_endpoint_recursion(v4_ep, &["10.245.0.0/16".to_string()]).is_ok());
        assert!(validate_no_endpoint_recursion(v4_ep, &["172.19.0.0/16".to_string()]).is_err());
        assert!(validate_no_endpoint_recursion(v4_ep, &["0.0.0.0/0".to_string()]).is_err());

        let v6_ep = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 2));
        assert!(validate_no_endpoint_recursion(v6_ep, &["fd00:1::/64".to_string()]).is_ok());
        assert!(validate_no_endpoint_recursion(v6_ep, &["2001:db8::/32".to_string()]).is_err());
    }
}
