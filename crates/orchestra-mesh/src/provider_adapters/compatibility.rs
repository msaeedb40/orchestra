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

/// Explicitly validated minor-version range for a supported CNI provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportedVersionRange {
    pub provider: CniPlugin,
    pub major: u32,
    pub min_minor: u32,
    pub max_minor: u32,
}

/// Pinned CNI compatibility matrix validated for Orchestra Mesh.
pub const SUPPORTED_CNI_VERSIONS: &[SupportedVersionRange] = &[
    SupportedVersionRange {
        provider: CniPlugin::Cilium,
        major: 1,
        min_minor: 14,
        max_minor: 17,
    },
    SupportedVersionRange {
        provider: CniPlugin::Calico,
        major: 3,
        min_minor: 26,
        max_minor: 29,
    },
];

/// Parses a `major.minor[.patch]` string (optionally prefixed with `v`).
pub fn parse_major_minor(version: &str) -> Option<(u32, u32)> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    let mut parts = trimmed.split(['.', '-', '+']);
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    Some((major, minor))
}

/// Validates a detected CNI provider version against `SUPPORTED_CNI_VERSIONS`.
pub fn validate_provider_version(provider: CniPlugin, version: &str) -> CompatibilityReport {
    let mut report = CompatibilityReport::compatible(provider);
    let Some(range) = SUPPORTED_CNI_VERSIONS
        .iter()
        .find(|r| r.provider == provider)
    else {
        report.push_issue(
            CompatibilitySeverity::Error,
            "UNSUPPORTED_PROVIDER",
            format!("CNI provider {provider:?} has no validated version matrix entry"),
        );
        return report;
    };
    let Some((major, minor)) = parse_major_minor(version) else {
        report.push_issue(
            CompatibilitySeverity::Error,
            "INVALID_PROVIDER_VERSION",
            format!("Could not parse {provider:?} version '{version}'"),
        );
        return report;
    };
    if major != range.major || minor < range.min_minor || minor > range.max_minor {
        report.push_issue(
            CompatibilitySeverity::Error,
            "UNSUPPORTED_PROVIDER_VERSION",
            format!(
                "{provider:?} version '{version}' is outside validated range {}.{}..{}.{}",
                range.major, range.min_minor, range.major, range.max_minor
            ),
        );
    } else {
        report.push_issue(
            CompatibilitySeverity::Info,
            "SUPPORTED_PROVIDER_VERSION",
            format!("{provider:?} version '{version}' matches validated compatibility matrix"),
        );
    }
    report
}

/// Validates that no two clusters have overlapping Pod CIDRs before enabling
/// direct cross-cluster Pod routing.
pub fn validate_cluster_pod_cidr_matrix(
    clusters: &[(String, ipnet::Ipv4Net)],
) -> Result<(), crate::error::MeshError> {
    for (i, (name_a, cidr_a)) in clusters.iter().enumerate() {
        for (name_b, cidr_b) in clusters.iter().skip(i + 1) {
            if name_a != name_b
                && (cidr_a.contains(&cidr_b.network()) || cidr_b.contains(&cidr_a.network()))
            {
                return Err(crate::error::MeshError::PodCidrOverlap {
                    cluster_a: name_a.clone(),
                    cluster_b: name_b.clone(),
                    cidr: format!("{cidr_a} <-> {cidr_b}"),
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supported_cni_version_matrix_validation() {
        assert_eq!(parse_major_minor("v1.15.6"), Some((1, 15)));
        assert_eq!(parse_major_minor("3.28.1-0"), Some((3, 28)));
        assert_eq!(parse_major_minor("invalid"), None);

        assert!(validate_provider_version(CniPlugin::Cilium, "v1.15.6").compatible);
        assert!(validate_provider_version(CniPlugin::Calico, "3.27.2").compatible);

        assert!(!validate_provider_version(CniPlugin::Cilium, "1.12.0").compatible);
        assert!(!validate_provider_version(CniPlugin::Calico, "3.30.0").compatible);
        assert!(!validate_provider_version(CniPlugin::Cilium, "unknown").compatible);
    }

    #[test]
    fn test_cluster_pod_cidr_matrix_rejects_overlap() {
        let ok = vec![
            ("cluster-a".to_string(), "10.244.0.0/16".parse().unwrap()),
            ("cluster-b".to_string(), "10.245.0.0/16".parse().unwrap()),
        ];
        assert!(validate_cluster_pod_cidr_matrix(&ok).is_ok());

        let overlap = vec![
            ("cluster-a".to_string(), "10.244.0.0/16".parse().unwrap()),
            ("cluster-b".to_string(), "10.244.128.0/17".parse().unwrap()),
        ];
        assert!(matches!(
            validate_cluster_pod_cidr_matrix(&overlap),
            Err(crate::error::MeshError::PodCidrOverlap { .. })
        ));
    }
}
