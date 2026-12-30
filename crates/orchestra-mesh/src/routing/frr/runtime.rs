//! Safe process supervision and atomic config rendering for isolated FRR `bgpd`.
//!
//! Never reads, signals, or modifies host-default FRR/BIRD/Quagga daemons.

use crate::error::MeshError;
use crate::routing::frr::FrrEngine;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Supervises an Orchestra-isolated FRR `bgpd` configuration and invocation lifecycle.
#[derive(Debug, Clone, Default)]
pub struct FrrSupervisor {
    pub state: FrrProcessState,
    last_written_config: Option<PathBuf>,
}

impl FrrSupervisor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the last configuration file path written by this supervisor.
    pub fn last_written_config(&self) -> Option<&Path> {
        self.last_written_config.as_deref()
    }

    /// Atomically writes `engine.render_config()` to `engine.config.config_path`.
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
}
