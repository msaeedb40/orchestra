//! eBPF program metadata and state representation.

use orchestra_core::error::EbpfError;
use serde::{Deserialize, Serialize};

/// Ownership classification for loaded eBPF programs.
/// Orchestra must never overwrite or detach programs owned by Cilium or Calico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProgramOwner {
    #[default]
    Orchestra,
    Cilium,
    Calico,
}

impl std::fmt::Display for ProgramOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Orchestra => write!(f, "orchestra"),
            Self::Cilium => write!(f, "cilium"),
            Self::Calico => write!(f, "calico"),
        }
    }
}

/// Type of eBPF hook program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgramType {
    Xdp,
    TcIngress,
    TcEgress,
    Tracepoint,
}

impl std::fmt::Display for ProgramType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Xdp => write!(f, "xdp"),
            Self::TcIngress => write!(f, "tc_ingress"),
            Self::TcEgress => write!(f, "tc_egress"),
            Self::Tracepoint => write!(f, "tracepoint"),
        }
    }
}

/// Metadata and runtime state for a loaded eBPF program.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgramInfo {
    pub name: String,
    pub program_type: ProgramType,
    pub target_interface: String,
    pub owner: ProgramOwner,
    pub is_loaded: bool,
    pub instructions: usize,
}

impl ProgramInfo {
    /// Returns true if this program is owned by an external CNI (Cilium or Calico).
    pub fn is_cni_owned(&self) -> bool {
        matches!(self.owner, ProgramOwner::Cilium | ProgramOwner::Calico)
    }
}

/// ProgramManager manages and tracks active in-kernel programs.
#[derive(Debug, Clone, Default)]
pub struct ProgramManager {
    programs: Vec<ProgramInfo>,
}

impl ProgramManager {
    pub fn new() -> Self {
        Self {
            programs: Vec::new(),
        }
    }

    /// Registers a loaded program. Refuses to overwrite a CNI-owned program with an Orchestra program.
    pub fn register_checked(&mut self, info: ProgramInfo) -> Result<(), EbpfError> {
        if let Some(existing) = self.programs.iter().find(|p| p.name == info.name)
            && existing.is_cni_owned()
            && info.owner == ProgramOwner::Orchestra
        {
            return Err(EbpfError::ProgramLoadFailed {
                program_name: existing.name.clone(),
                reason: format!("Cannot overwrite {}-owned eBPF program", existing.owner),
            });
        }
        self.programs.retain(|p| p.name != info.name);
        self.programs.push(info);
        Ok(())
    }

    /// Registers a loaded program (preserving CNI-owned programs against Orchestra overwrite).
    pub fn register(&mut self, info: ProgramInfo) {
        let _ = self.register_checked(info);
    }

    /// Detaches/unregisters an Orchestra-owned program by name.
    /// Refuses to detach programs owned by Cilium or Calico.
    pub fn unregister_orchestra_program(
        &mut self,
        name: &str,
    ) -> Result<Option<ProgramInfo>, EbpfError> {
        if let Some(idx) = self.programs.iter().position(|p| p.name == name) {
            if self.programs[idx].is_cni_owned() {
                return Err(EbpfError::ProgramLoadFailed {
                    program_name: self.programs[idx].name.clone(),
                    reason: format!(
                        "Cannot detach {}-owned eBPF program",
                        self.programs[idx].owner
                    ),
                });
            }
            return Ok(Some(self.programs.remove(idx)));
        }
        Ok(None)
    }

    /// Lists programs filtered by owner.
    pub fn list_by_owner(&self, owner: ProgramOwner) -> Vec<&ProgramInfo> {
        self.programs.iter().filter(|p| p.owner == owner).collect()
    }

    /// Returns all registered programs.
    pub fn list(&self) -> &[ProgramInfo] {
        &self.programs
    }

    /// Finds a program by name.
    pub fn find(&self, name: &str) -> Option<&ProgramInfo> {
        self.programs.iter().find(|p| p.name == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_program_manager() {
        let mut mgr = ProgramManager::new();
        mgr.register(ProgramInfo {
            name: "orchestra_tc_ingress".to_string(),
            program_type: ProgramType::TcIngress,
            target_interface: "orch-br0".to_string(),
            owner: ProgramOwner::Orchestra,
            is_loaded: true,
            instructions: 128,
        });

        assert_eq!(mgr.list().len(), 1);
        let prog = mgr.find("orchestra_tc_ingress").unwrap();
        assert_eq!(prog.program_type, ProgramType::TcIngress);
        assert_eq!(prog.owner, ProgramOwner::Orchestra);
        assert!(prog.is_loaded);
    }

    #[test]
    fn test_cni_program_ownership_protection() {
        let mut mgr = ProgramManager::new();
        mgr.register_checked(ProgramInfo {
            name: "cilium_tc_ingress".to_string(),
            program_type: ProgramType::TcIngress,
            target_interface: "eth0".to_string(),
            owner: ProgramOwner::Cilium,
            is_loaded: true,
            instructions: 512,
        })
        .unwrap();

        // Orchestra must not overwrite or detach Cilium-owned programs.
        assert!(
            mgr.register_checked(ProgramInfo {
                name: "cilium_tc_ingress".to_string(),
                program_type: ProgramType::TcIngress,
                target_interface: "eth0".to_string(),
                owner: ProgramOwner::Orchestra,
                is_loaded: true,
                instructions: 64,
            })
            .is_err()
        );
        assert!(
            mgr.unregister_orchestra_program("cilium_tc_ingress")
                .is_err()
        );
        assert_eq!(mgr.list_by_owner(ProgramOwner::Cilium).len(), 1);
    }
}
