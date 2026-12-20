//! Orchestra Mesh compatibility validation models and BPF isolation helpers.

use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};

/// Canonical BPF filesystem root owned exclusively by Orchestra Mesh.
pub const ORCHESTRA_MESH_BPF_ROOT: &str = "/sys/fs/bpf/orchestra/mesh";

/// CNI-owned BPF filesystem roots that Orchestra Mesh must never mutate.
pub const PROTECTED_CNI_BPF_ROOTS: &[&str] = &["/sys/fs/bpf/cilium", "/sys/fs/bpf/calico"];

/// Severity of a compatibility finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompatibilitySeverity {
    Info,
    Warning,
    Error,
}

/// A single compatibility check finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityIssue {
    pub severity: CompatibilitySeverity,
    pub code: String,
    pub message: String,
}

/// Result of validating coexistence between Orchestra Mesh and a local CNI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityReport {
    pub provider: CniPlugin,
    pub compatible: bool,
    pub bpf_isolated: bool,
    pub cni_mutated: bool,
    pub issues: Vec<CompatibilityIssue>,
}

impl CompatibilityReport {
    /// Builds a clean, compatible report with zero mutations to CNI-owned resources.
    pub fn compatible(provider: CniPlugin) -> Self {
        Self {
            provider,
            compatible: true,
            bpf_isolated: true,
            cni_mutated: false,
            issues: Vec::new(),
        }
    }

    /// Appends an issue and marks the report incompatible if the severity is `Error`.
    pub fn push_issue(
        &mut self,
        severity: CompatibilitySeverity,
        code: impl Into<String>,
        message: impl Into<String>,
    ) {
        if severity == CompatibilitySeverity::Error {
            self.compatible = false;
        }
        self.issues.push(CompatibilityIssue {
            severity,
            code: code.into(),
            message: message.into(),
        });
    }
}

/// Returns true if `path` is safely scoped under Orchestra Mesh's BPF root
/// and does not target any Cilium- or Calico-owned BPF path.
pub fn is_isolated_orchestra_bpf_path(path: &str) -> bool {
    let normalized = path.trim_end_matches('/');
    if PROTECTED_CNI_BPF_ROOTS
        .iter()
        .any(|root| normalized == *root || normalized.starts_with(&format!("{root}/")))
    {
        return false;
    }
    normalized == ORCHESTRA_MESH_BPF_ROOT
        || normalized.starts_with(&format!("{ORCHESTRA_MESH_BPF_ROOT}/"))
}
