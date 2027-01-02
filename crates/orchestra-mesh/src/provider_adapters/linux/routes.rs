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

/// Policy-routing rule priority for Orchestra Mesh routes.
/// Placed between `local` (100) and `main` (32766) to avoid colliding with
/// Cilium's fwmark rule (priority 9) or the default kernel tables.
pub const ORCHESTRA_RULE_PRIORITY: u32 = 200;

/// Returns true if `ip rule show` output contains a rule at `priority` that routes
/// to any table other than `ORCHESTRA_ROUTE_TABLE` (200), indicating a conflict.
pub fn detect_rule_priority_conflict(ip_rule_output: &str, priority: u32) -> bool {
    let prio_prefix = format!("{priority}:");
    let expected_table = ORCHESTRA_ROUTE_TABLE.to_string();
    ip_rule_output.lines().any(|line| {
        let mut tokens = line.split_whitespace();
        if tokens.next() != Some(prio_prefix.as_str()) {
            return false;
        }
        while let Some(tok) = tokens.next() {
            if tok == "lookup"
                && let Some(table) = tokens.next()
            {
                return table != expected_table;
            }
        }
        false
    })
}

/// Returns true if `ip rule show` output already contains a rule routing `destination`
/// into `ORCHESTRA_ROUTE_TABLE` at `ORCHESTRA_RULE_PRIORITY`.
pub fn rule_matches_orchestra_table(ip_rule_output: &str, destination: Ipv4Net) -> bool {
    let dest = destination.to_string();
    let table_token = format!("lookup {ORCHESTRA_ROUTE_TABLE}");
    let prio_prefix = format!("{ORCHESTRA_RULE_PRIORITY}:");

    ip_rule_output.lines().any(|line| {
        let trimmed = line.trim();
        trimmed.starts_with(&prio_prefix)
            && trimmed.contains(&format!("to {dest}"))
            && trimmed.contains(&table_token)
    })
}

/// Idempotently installs an Orchestra-owned policy rule routing `destination`
/// into `ORCHESTRA_ROUTE_TABLE` (200) at `ORCHESTRA_RULE_PRIORITY` (200).
pub fn ensure_orchestra_rule(destination: Ipv4Net) -> Result<(), MeshError> {
    let show = Command::new("ip")
        .args(["rule", "show"])
        .output()
        .map_err(|e| MeshError::BgpError(format!("failed to invoke ip rule show: {e}")))?;
    if !show.status.success() {
        return Err(MeshError::BgpError(format!(
            "ip rule show failed: {}",
            String::from_utf8_lossy(&show.stderr).trim()
        )));
    }
    let stdout = String::from_utf8_lossy(&show.stdout);
    if rule_matches_orchestra_table(&stdout, destination) {
        return Ok(());
    }

    let dest = destination.to_string();
    let table = ORCHESTRA_ROUTE_TABLE.to_string();
    let prio = ORCHESTRA_RULE_PRIORITY.to_string();
    let out = Command::new("ip")
        .args([
            "rule", "add", "to", &dest, "lookup", &table, "priority", &prio,
        ])
        .output()
        .map_err(|e| MeshError::BgpError(format!("failed to invoke ip rule add: {e}")))?;
    if !out.status.success() {
        return Err(MeshError::BgpError(format!(
            "ip rule add failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

/// Removes the Orchestra-owned policy rule for `destination` from table `200`.
pub fn delete_orchestra_rule(destination: Ipv4Net) -> Result<(), MeshError> {
    let dest = destination.to_string();
    let table = ORCHESTRA_ROUTE_TABLE.to_string();
    let prio = ORCHESTRA_RULE_PRIORITY.to_string();
    let out = Command::new("ip")
        .args([
            "rule", "del", "to", &dest, "lookup", &table, "priority", &prio,
        ])
        .output()
        .map_err(|e| MeshError::BgpError(format!("failed to invoke ip rule del: {e}")))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !stderr.contains("No such file or directory") {
            return Err(MeshError::BgpError(format!(
                "ip rule del failed: {}",
                stderr.trim()
            )));
        }
    }
    Ok(())
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rule_matches_orchestra_table() {
        let sample = "\
9:\tfrom all fwmark 0x200/0xf00 lookup 2004
100:\tfrom all lookup local
200:\tfrom all to 10.40.0.0/16 lookup 200
32766:\tfrom all lookup main
32767:\tfrom all lookup default
";
        let remote: Ipv4Net = "10.40.0.0/16".parse().unwrap();
        let other: Ipv4Net = "10.38.0.0/16".parse().unwrap();
        assert!(rule_matches_orchestra_table(sample, remote));
        assert!(!rule_matches_orchestra_table(sample, other));
        assert!(!detect_rule_priority_conflict(
            sample,
            ORCHESTRA_RULE_PRIORITY
        ));
        assert!(detect_rule_priority_conflict(
            "200:\tfrom all lookup 2004\n",
            ORCHESTRA_RULE_PRIORITY
        ));
    }
}
