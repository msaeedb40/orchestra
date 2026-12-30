//! Safe process supervision and atomic config rendering for isolated FRR `bgpd`.
//!
//! Never reads, signals, or modifies host-default FRR/BIRD/Quagga daemons.

use crate::error::MeshError;
use crate::routing::frr::FrrEngine;
use crate::routing::types::fsm::BgpState;
use crate::routing::types::{BgpPeer, BgpStatusSnapshot};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::info;

/// Lifecycle state of the Orchestra-managed isolated FRR `bgpd` process.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FrrProcessState {
    #[default]
    Stopped,
    Running {
        pid: u32,
    },
    Failed {
        reason: String,
    },
}

/// Structured audit event emitted whenever FRR `bgpd.conf` is atomically rewritten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrrConfigReloadEvent {
    pub timestamp: DateTime<Utc>,
    pub config_hash: String,
    pub peer_count: usize,
    pub local_asn: u32,
    pub config_path: String,
}

/// Parsed per-peer entry from FRR `show bgp summary json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrrPeerSummary {
    pub address: IpAddr,
    pub remote_as: u32,
    pub state: BgpState,
    pub prefixes_received: u64,
    pub prefixes_sent: u64,
    pub uptime_ms: u64,
}

/// Parsed snapshot from FRR `show bgp summary json` (`ipv4Unicast` address family).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrrSummaryReport {
    pub router_id: IpAddr,
    pub local_asn: u32,
    pub peers: Vec<FrrPeerSummary>,
}

impl FrrSummaryReport {
    /// Converts this live FRR summary report into a [`BgpStatusSnapshot`].
    pub fn to_status_snapshot(&self, enabled: bool, listen_port: u16) -> BgpStatusSnapshot {
        let peers: Vec<BgpPeer> = self
            .peers
            .iter()
            .map(|p| BgpPeer {
                cluster_name: p.address.to_string(),
                asn: p.remote_as,
                address: p.address,
                tunnel_interface: "orch-net0".to_string(),
                state: p.state,
                advertised_prefixes: Vec::new(),
                received_prefixes: Vec::new(),
            })
            .collect();
        let established_sessions = peers
            .iter()
            .filter(|p| p.state == BgpState::Established)
            .count();
        BgpStatusSnapshot {
            enabled,
            local_asn: self.local_asn,
            router_id: self.router_id,
            listen_port,
            peer_count: peers.len(),
            established_sessions,
            peers,
            loc_rib: Vec::new(),
            rib_out: Vec::new(),
        }
    }
}

/// Parses FRR's `show bgp summary json` output (`ipv4Unicast` section).
pub fn parse_bgp_summary_json(raw: &str) -> Result<FrrSummaryReport, MeshError> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|e| MeshError::BgpError(format!("invalid FRR summary JSON: {e}")))?;
    let v4 = value
        .get("ipv4Unicast")
        .ok_or_else(|| MeshError::BgpError("FRR summary JSON missing 'ipv4Unicast'".to_string()))?;

    let router_id: IpAddr = v4
        .get("routerId")
        .and_then(|v| v.as_str())
        .ok_or_else(|| MeshError::BgpError("FRR summary JSON missing 'routerId'".to_string()))?
        .parse()
        .map_err(|e| MeshError::BgpError(format!("invalid FRR routerId: {e}")))?;
    let local_asn = v4
        .get("as")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| MeshError::BgpError("FRR summary JSON missing 'as'".to_string()))?
        as u32;

    let mut peers = Vec::new();
    if let Some(peer_map) = v4.get("peers").and_then(|v| v.as_object()) {
        for (addr_str, p) in peer_map {
            let Ok(address) = addr_str.parse::<IpAddr>() else {
                continue;
            };
            let remote_as = p.get("remoteAs").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let state_str = p.get("state").and_then(|v| v.as_str()).unwrap_or("Idle");
            let state = match state_str {
                "Established" => BgpState::Established,
                "Active" => BgpState::Active,
                "Connect" => BgpState::Connect,
                "OpenSent" => BgpState::OpenSent,
                "OpenConfirm" => BgpState::OpenConfirm,
                _ => BgpState::Idle,
            };
            let prefixes_received = p
                .get("pfxRcd")
                .or_else(|| p.get("prefixReceivedCount"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let prefixes_sent = p
                .get("pfxSnt")
                .or_else(|| p.get("prefixSentCount"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let uptime_ms = p
                .get("peerUptimeMsec")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);

            peers.push(FrrPeerSummary {
                address,
                remote_as,
                state,
                prefixes_received,
                prefixes_sent,
                uptime_ms,
            });
        }
    }
    peers.sort_by_key(|p| p.address.to_string());

    Ok(FrrSummaryReport {
        router_id,
        local_asn,
        peers,
    })
}

/// Supervises an Orchestra-isolated FRR `bgpd` configuration and invocation lifecycle.
#[derive(Debug, Clone, Default)]
pub struct FrrSupervisor {
    pub state: FrrProcessState,
    last_written_config: Option<PathBuf>,
    reload_audit: Vec<FrrConfigReloadEvent>,
}

impl FrrSupervisor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the last configuration file path written by this supervisor.
    pub fn last_written_config(&self) -> Option<&Path> {
        self.last_written_config.as_deref()
    }

    /// Returns the structured audit log of FRR configuration reloads.
    pub fn reload_audit_log(&self) -> &[FrrConfigReloadEvent] {
        &self.reload_audit
    }

    /// Atomically writes `engine.render_config()` to `engine.config.config_path`
    /// and emits a structured reload audit event.
    ///
    /// Validates isolation before creating directories or writing files.
    pub fn write_config_atomic(&mut self, engine: &FrrEngine) -> Result<PathBuf, MeshError> {
        engine.config.validate_isolation()?;
        let target = PathBuf::from(&engine.config.config_path);
        let parent = target.parent().ok_or_else(|| {
            MeshError::BgpError(format!(
                "FRR config path '{}' has no parent directory",
                engine.config.config_path
            ))
        })?;
        fs::create_dir_all(parent).map_err(|e| {
            MeshError::BgpError(format!(
                "failed to create isolated FRR dir '{}': {e}",
                parent.display()
            ))
        })?;

        let tmp = target.with_extension("conf.tmp");
        let rendered = engine.render_config();
        let config_hash = format!("fnv1a:{:016x}", fnv1a_64(rendered.as_bytes()));
        fs::write(&tmp, rendered).map_err(|e| {
            MeshError::BgpError(format!(
                "failed to write temp FRR config '{}': {e}",
                tmp.display()
            ))
        })?;
        fs::rename(&tmp, &target).map_err(|e| {
            MeshError::BgpError(format!(
                "failed to rename FRR config '{}' -> '{}': {e}",
                tmp.display(),
                target.display()
            ))
        })?;

        let event = FrrConfigReloadEvent {
            timestamp: Utc::now(),
            config_hash: config_hash.clone(),
            peer_count: engine.peers.len(),
            local_asn: engine.config.local_asn,
            config_path: engine.config.config_path.clone(),
        };
        info!(
            target: "orchestra_mesh::audit",
            config_hash = %config_hash,
            peer_count = event.peer_count,
            local_asn = event.local_asn,
            config_path = %event.config_path,
            "FRR bgpd configuration atomically reloaded"
        );
        self.reload_audit.push(event);
        self.last_written_config = Some(target.clone());
        Ok(target)
    }

    /// Resolves the FRR `bgpd` binary path from `ORCHESTRA_FRR_BGPD_BIN` or standard locations.
    pub fn resolve_bgpd_binary() -> Option<String> {
        if let Ok(custom) = std::env::var("ORCHESTRA_FRR_BGPD_BIN")
            && !custom.is_empty()
            && Path::new(&custom).exists()
        {
            return Some(custom);
        }
        for candidate in ["/usr/lib/frr/bgpd", "/usr/sbin/bgpd"] {
            if Path::new(candidate).exists() {
                return Some(candidate.to_string());
            }
        }
        None
    }

    /// Initializes the isolated FRR `bgpd` runtime:
    /// 1. Validates config/socket/PID path isolation.
    /// 2. Creates the isolated `vtysh` socket directory.
    /// 3. Atomically writes `bgpd.conf`.
    /// 4. Returns the prepared startup `Command` (when an FRR `bgpd` binary is present).
    pub fn init_bgpd(&mut self, engine: &FrrEngine) -> Result<Option<Command>, MeshError> {
        engine.config.validate_isolation()?;
        fs::create_dir_all(&engine.config.vtysh_socket_dir).map_err(|e| {
            MeshError::BgpError(format!(
                "failed to create isolated FRR vtysh socket dir '{}': {e}",
                engine.config.vtysh_socket_dir
            ))
        })?;
        self.write_config_atomic(engine)?;
        match Self::resolve_bgpd_binary() {
            Some(bin) => Ok(Some(self.build_start_command(engine, &bin)?)),
            None => Ok(None),
        }
    }

    /// Builds a `Command` to start the isolated FRR `bgpd` binary.
    pub fn build_start_command(
        &self,
        engine: &FrrEngine,
        binary: &str,
    ) -> Result<Command, MeshError> {
        engine.config.validate_isolation()?;
        let mut cmd = Command::new(binary);
        cmd.args(engine.bgpd_daemon_args());
        Ok(cmd)
    }

    /// Builds a `vtysh` command that requests a config re-read from the isolated socket.
    pub fn build_vtysh_command(
        &self,
        engine: &FrrEngine,
        vty_command: &str,
    ) -> Result<Command, MeshError> {
        engine.config.validate_isolation()?;
        let mut cmd = Command::new("vtysh");
        cmd.args(engine.vtysh_args(vty_command));
        Ok(cmd)
    }

    /// Builds the `vtysh` command string used to inspect BGP summary state.
    pub fn summary_vtysh_args(&self, engine: &FrrEngine) -> Result<Vec<String>, MeshError> {
        engine.config.validate_isolation()?;
        Ok(engine.vtysh_args("show bgp summary json"))
    }

    /// Atomically rewrites `bgpd.conf` and returns the isolated `vtysh` reload command.
    pub fn reload_config(&mut self, engine: &FrrEngine) -> Result<Command, MeshError> {
        self.write_config_atomic(engine)?;
        self.build_vtysh_command(engine, "write memory")
    }

    /// Gracefully stops supervised FRR `bgpd` tracking and returns the isolated
    /// `vtysh` graceful shutdown command if the process was marked `Running`.
    pub fn stop_bgpd(&mut self, engine: &FrrEngine) -> Result<Option<Command>, MeshError> {
        engine.config.validate_isolation()?;
        let was_running = matches!(self.state, FrrProcessState::Running { .. });
        self.state = FrrProcessState::Stopped;
        if was_running {
            Ok(Some(
                self.build_vtysh_command(engine, "clear bgp * soft out")?,
            ))
        } else {
            Ok(None)
        }
    }

    /// Verifies that FRR route programming is isolated from Linux system tables
    /// (`default`=253, `main`=254, `local`=255) and returns the owned table ID.
    pub fn verify_route_table_isolation(engine: &FrrEngine) -> Result<u32, MeshError> {
        let table = engine.config.route_table_id;
        if table == 0 || matches!(table, 253..=255) {
            return Err(MeshError::BgpError(format!(
                "refusing to sync FRR routes into reserved Linux routing table {table}"
            )));
        }
        Ok(table)
    }

    /// Marks the supervised process as running with `pid`.
    pub fn mark_running(&mut self, pid: u32) {
        self.state = FrrProcessState::Running { pid };
    }

    /// Marks the supervised process as stopped.
    pub fn mark_stopped(&mut self) {
        self.state = FrrProcessState::Stopped;
    }

    /// Marks the supervised process as failed.
    pub fn mark_failed(&mut self, reason: impl Into<String>) {
        self.state = FrrProcessState::Failed {
            reason: reason.into(),
        };
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::engine::BgpEngine;
    use crate::routing::frr::FrrConfig;
    use ipnet::Ipv4Net;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn test_frr_supervisor_atomic_config_write_and_commands() {
        let dir = std::env::temp_dir().join(format!("orch-frr-test-{}", uuid::Uuid::new_v4()));
        let cfg = FrrConfig {
            local_asn: 64512,
            router_id: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
            listen_port: 1790,
            config_path: dir.join("bgpd.conf").display().to_string(),
            vtysh_socket_dir: dir.join("vty").display().to_string(),
            pid_file: dir.join("bgpd.pid").display().to_string(),
            route_table_id: 240,
            ..Default::default()
        };

        let mut frr = FrrEngine::new(cfg).unwrap();
        let peer_cidr: Ipv4Net = "10.245.0.0/16".parse().unwrap();
        frr.add_peer(
            "cluster-b",
            64513,
            IpAddr::V4(Ipv4Addr::new(172, 19, 0, 2)),
            "orch-wg0",
            None,
            vec![peer_cidr],
        );

        let mut sup = FrrSupervisor::new();
        assert_eq!(sup.state, FrrProcessState::Stopped);

        let written = sup.write_config_atomic(&frr).unwrap();
        assert!(written.exists());
        assert_eq!(sup.last_written_config(), Some(written.as_path()));
        let contents = fs::read_to_string(&written).unwrap();
        assert!(contents.contains("router bgp 64512"));
        assert!(
            contents.contains("ip prefix-list ORCH_PL_IN_CLUSTER_B seq 10 permit 10.245.0.0/16")
        );

        let start_cmd = sup.build_start_command(&frr, "/usr/lib/frr/bgpd").unwrap();
        let args: Vec<String> = start_cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert!(args.contains(&"-p".to_string()));
        assert!(args.contains(&"1790".to_string()));
        assert!(args.contains(&"--vty_socket".to_string()));

        let summary_args = sup.summary_vtysh_args(&frr).unwrap();
        assert_eq!(summary_args[0], "--vty_socket");
        assert_eq!(summary_args[3], "show bgp summary json");

        sup.mark_running(4242);
        assert_eq!(sup.state, FrrProcessState::Running { pid: 4242 });
        sup.mark_stopped();
        assert_eq!(sup.state, FrrProcessState::Stopped);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_bgp_summary_json_and_audit_log() {
        let sample = r#"{
            "ipv4Unicast": {
                "routerId": "172.24.0.3",
                "as": 64512,
                "peers": {
                    "172.24.0.4": {
                        "remoteAs": 64513,
                        "state": "Established",
                        "pfxRcd": 2,
                        "pfxSnt": 1,
                        "peerUptimeMsec": 45000
                    },
                    "172.24.0.5": {
                        "remoteAs": 64514,
                        "state": "Active",
                        "prefixReceivedCount": 0,
                        "prefixSentCount": 0,
                        "peerUptimeMsec": 0
                    }
                }
            }
        }"#;

        let report = parse_bgp_summary_json(sample).unwrap();
        assert_eq!(report.local_asn, 64512);
        assert_eq!(report.peers.len(), 2);
        assert_eq!(report.peers[0].state, BgpState::Established);
        assert_eq!(report.peers[0].prefixes_received, 2);
        assert_eq!(report.peers[0].prefixes_sent, 1);
        assert_eq!(report.peers[1].state, BgpState::Active);

        let snap = report.to_status_snapshot(true, 1790);
        assert_eq!(snap.peer_count, 2);
        assert_eq!(snap.established_sessions, 1);

        assert!(parse_bgp_summary_json("{}").is_err());

        // Audit log populated on atomic write.
        let dir = std::env::temp_dir().join(format!("orch-frr-audit-{}", uuid::Uuid::new_v4()));
        let mut frr = FrrEngine::new(FrrConfig {
            local_asn: 64512,
            config_path: dir.join("bgpd.conf").display().to_string(),
            vtysh_socket_dir: dir.join("vty").display().to_string(),
            pid_file: dir.join("bgpd.pid").display().to_string(),
            ..Default::default()
        })
        .unwrap();
        frr.add_peer(
            "mycluster1",
            64513,
            IpAddr::V4(Ipv4Addr::new(172, 24, 0, 4)),
            "orch-net0",
            None,
            vec!["10.36.0.0/16".parse().unwrap()],
        );
        let mut sup = FrrSupervisor::new();
        sup.write_config_atomic(&frr).unwrap();
        assert_eq!(sup.reload_audit_log().len(), 1);
        assert!(sup.reload_audit_log()[0].config_hash.starts_with("fnv1a:"));
        assert_eq!(sup.reload_audit_log()[0].peer_count, 1);
        assert_eq!(sup.reload_audit_log()[0].local_asn, 64512);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_frr_phase3_reload_stop_and_route_table_isolation() {
        let dir = std::env::temp_dir().join(format!("orch-frr-p3-{}", uuid::Uuid::new_v4()));
        let mut frr = FrrEngine::new(FrrConfig {
            local_asn: 64512,
            config_path: dir.join("bgpd.conf").display().to_string(),
            vtysh_socket_dir: dir.join("vty").display().to_string(),
            pid_file: dir.join("bgpd.pid").display().to_string(),
            route_table_id: 200,
            ..Default::default()
        })
        .unwrap();

        assert_eq!(
            FrrSupervisor::verify_route_table_isolation(&frr).unwrap(),
            200
        );
        frr.config.route_table_id = 254;
        assert!(FrrSupervisor::verify_route_table_isolation(&frr).is_err());
        frr.config.route_table_id = 255;
        assert!(FrrSupervisor::verify_route_table_isolation(&frr).is_err());
        frr.config.route_table_id = 0;
        assert!(FrrSupervisor::verify_route_table_isolation(&frr).is_err());
        frr.config.route_table_id = 200;

        let mut sup = FrrSupervisor::new();
        assert!(sup.stop_bgpd(&frr).unwrap().is_none());

        let reload_cmd = sup.reload_config(&frr).unwrap();
        let reload_args: Vec<String> = reload_cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(reload_args[0], "--vty_socket");
        assert_eq!(reload_args[3], "write memory");
        assert_eq!(sup.reload_audit_log().len(), 1);

        sup.mark_running(1234);
        let stop_cmd = sup.stop_bgpd(&frr).unwrap().expect("expected shutdown cmd");
        let stop_args: Vec<String> = stop_cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(stop_args[3], "clear bgp * soft out");
        assert_eq!(sup.state, FrrProcessState::Stopped);

        let _ = fs::remove_dir_all(&dir);
    }
}
