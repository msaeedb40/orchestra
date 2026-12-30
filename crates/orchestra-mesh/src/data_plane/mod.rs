//! Orchestra Mesh eBPF-coordinated data plane.
//!
//! Coordinates cross-cluster routing, forwarding, and telemetry hooks
//! while preserving Cilium and Calico ownership of local CNI eBPF programs.

pub mod firewall;
pub mod hook_probe;
pub mod pins;

#[cfg(feature = "custom-conntrack")]
use crate::conntrack::MeshConntrack;
use crate::error::MeshError;
use crate::forwarding::ForwardingEngine;
use crate::routing::RoutingManager;
use orchestra_ebpf::{ProgramInfo, ProgramManager, ProgramOwner, ProgramType};
use std::path::PathBuf;

/// Outcome of attempting to attach an Orchestra-owned eBPF hook on an interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataplaneAttachMode {
    /// Orchestra eBPF hook attached and pinned under `/sys/fs/bpf/orchestra/mesh/programs/`.
    EbpfAttached { pin_path: PathBuf },
    /// Conflicting or unsupported hook detected; fell back safely to WireGuard + Netlink baseline.
    BaselineFallback { reason: String },
}

/// Coordinates mesh dataplane state and Orchestra-owned eBPF hooks.
#[derive(Debug, Clone, Default)]
pub struct MeshDataPlane {
    pub routing: RoutingManager,
    pub forwarding: ForwardingEngine,
    #[cfg(feature = "custom-conntrack")]
    pub conntrack: MeshConntrack,
    pub ebpf_programs: ProgramManager,
}

impl MeshDataPlane {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attaches an Orchestra-owned mesh eBPF hook on the given tunnel/gateway interface
    /// without touching Cilium or Calico programs.
    ///
    /// Also validates that the program pin path lives strictly under
    /// `/sys/fs/bpf/orchestra/mesh/programs/`.
    pub fn attach_mesh_hook(&mut self, interface: &str) -> Result<PathBuf, MeshError> {
        let probe = hook_probe::probe_interface_hooks(interface)?;
        if !probe.safe_to_attach {
            return Err(MeshError::DataplaneError(format!(
                "refusing to attach mesh hook on '{interface}': {}",
                probe.reason
            )));
        }
        let name = format!("orchestra_mesh_tc_{interface}");
        let pin_path = pins::program_pin_path(&name)?;
        let info = ProgramInfo {
            name,
            program_type: ProgramType::TcIngress,
            target_interface: interface.to_string(),
            owner: ProgramOwner::Orchestra,
            is_loaded: true,
            instructions: 192,
        };
        self.ebpf_programs
            .register_checked(info)
            .map_err(|e| MeshError::DataplaneError(e.to_string()))?;
        Ok(pin_path)
    }

    /// Attempts to attach an Orchestra-owned eBPF hook, degrading safely to
    /// `BaselineFallback` (WireGuard + Netlink) if a provider hook conflicts.
    pub fn try_attach_mesh_hook(&mut self, interface: &str) -> DataplaneAttachMode {
        match self.attach_mesh_hook(interface) {
            Ok(pin_path) => DataplaneAttachMode::EbpfAttached { pin_path },
            Err(err) => DataplaneAttachMode::BaselineFallback {
                reason: err.to_string(),
            },
        }
    }

    /// Detaches all Orchestra-owned mesh hooks and clears routing state.
    pub fn clear(&mut self) {
        self.routing.clear();
        #[cfg(feature = "custom-conntrack")]
        self.conntrack.clear();
        let orchestra_names: Vec<String> = self
            .ebpf_programs
            .list_by_owner(ProgramOwner::Orchestra)
            .into_iter()
            .map(|p| p.name.clone())
            .collect();
        for name in orchestra_names {
            let _ = self.ebpf_programs.unregister_orchestra_program(&name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_try_attach_mesh_hook_falls_back_safely_on_provider_interfaces() {
        let mut dp = MeshDataPlane::new();

        match dp.try_attach_mesh_hook("cilium_host") {
            DataplaneAttachMode::BaselineFallback { reason } => {
                assert!(reason.contains("cilium_host"));
            }
            other => panic!("expected BaselineFallback for cilium_host, got {other:?}"),
        }

        match dp.try_attach_mesh_hook("cali0") {
            DataplaneAttachMode::BaselineFallback { reason } => {
                assert!(reason.contains("cali0"));
            }
            other => panic!("expected BaselineFallback for cali0, got {other:?}"),
        }

        match dp.try_attach_mesh_hook("orch-wg0") {
            DataplaneAttachMode::EbpfAttached { pin_path } => {
                assert!(pin_path.starts_with(pins::MESH_BPF_PROGRAMS_DIR));
            }
            other => panic!("expected EbpfAttached for orch-wg0, got {other:?}"),
        }
    }
}
