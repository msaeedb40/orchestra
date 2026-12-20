//! Linux routing table inspection (read-only).

use crate::error::MeshError;
use crate::provider_adapters::linux::interfaces::is_orchestra_mesh_interface;
use crate::provider_adapters::network_info::RouteInfo;
use ipnet::Ipv4Net;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::process::Command;

/// Dedicated Linux routing table owned exclusively by Orchestra Mesh.
/// Prevents mutating the host `main` table (254) or CNI-owned tables.
pub const ORCHESTRA_ROUTE_TABLE: u32 = 200;

/// Installs or replaces a cross-cluster route in Orchestra's dedicated table (`200`)
/// pointing at an Orchestra-owned `orch-*` tunnel interface.
pub fn replace_orchestra_route(
    destination: Ipv4Net,
    interface: &str,
    gateway: Option<IpAddr>,
) -> Result<(), MeshError> {
    if !is_orchestra_mesh_interface(interface) {
        return Err(MeshError::BgpError(format!(
            "refusing to program route on non-Orchestra interface '{interface}'"
        )));
    }
    let dest = destination.to_string();
    let table = ORCHESTRA_ROUTE_TABLE.to_string();
    let mut args = vec!["route", "replace", &dest, "dev", interface, "table", &table];
    let gw_str;
    if let Some(gw) = gateway {
        gw_str = gw.to_string();
        args.push("via");
        args.push(&gw_str);
    }

    let out = Command::new("ip")
        .args(&args)
        .output()
        .map_err(|e| MeshError::BgpError(format!("failed to invoke ip route replace: {e}")))?;
    if !out.status.success() {
        return Err(MeshError::BgpError(format!(
            "ip route replace failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// Deletes a cross-cluster route from Orchestra's dedicated table (`200`).
pub fn delete_orchestra_route(destination: Ipv4Net, interface: &str) -> Result<(), MeshError> {
    if !is_orchestra_mesh_interface(interface) {
        return Err(MeshError::BgpError(format!(
            "refusing to delete route on non-Orchestra interface '{interface}'"
        )));
    }
    let dest = destination.to_string();
    let table = ORCHESTRA_ROUTE_TABLE.to_string();
    let out = Command::new("ip")
        .args(["route", "del", &dest, "dev", interface, "table", &table])
        .output()
        .map_err(|e| MeshError::BgpError(format!("failed to invoke ip route del: {e}")))?;
    if !out.status.success() {
        return Err(MeshError::BgpError(format!(
            "ip route del failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// Reads IPv4 routes from `/proc/net/route` without mutating any kernel route table.
pub fn list_ipv4_routes() -> Result<Vec<RouteInfo>, MeshError> {
    let route_path = Path::new("/proc/net/route");
    if !route_path.exists() {
        return Ok(Vec::new());
    }

    let contents = fs::read_to_string(route_path)
        .map_err(|e| MeshError::ProviderError(format!("failed to read /proc/net/route: {e}")))?;

    Ok(parse_proc_net_route(&contents))
}

/// Parses Linux `/proc/net/route` format into `RouteInfo` entries.
pub fn parse_proc_net_route(contents: &str) -> Vec<RouteInfo> {
    let mut routes = Vec::new();
    for line in contents.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 8 {
            continue;
        }
        let iface = cols[0];
        let Some(dest) = parse_le_hex_ipv4(cols[1]) else {
            continue;
        };
        let Some(gw) = parse_le_hex_ipv4(cols[2]) else {
            continue;
        };
        let Some(mask) = parse_le_hex_ipv4(cols[7]) else {
            continue;
        };
        let prefix_len = u32::from(mask).count_ones() as u8;
        let Ok(destination) = Ipv4Net::new(dest, prefix_len) else {
            continue;
        };
        let gateway = (!gw.is_unspecified()).then_some(IpAddr::V4(gw));
        routes.push(RouteInfo {
            destination,
            gateway,
            output_interface: Some(iface.to_string()),
            table: 254, // main table
        });
    }
    routes
}

fn parse_le_hex_ipv4(hex: &str) -> Option<Ipv4Addr> {
    let raw = u32::from_str_radix(hex, 16).ok()?;
    Some(Ipv4Addr::from(u32::from_le(raw).to_be()))
}
