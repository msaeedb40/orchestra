use serde::{Deserialize, Serialize};

/// RBAC roles defined by the Orchestra Observability security architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Viewer,
    Operator,
    NetworkAdmin,
    SecurityAdmin,
    ClusterAdmin,
    SuperAdmin,
    SecurityAuditor,
}

impl Role {
    pub fn from_header(value: Option<&str>) -> Self {
        match value.unwrap_or("viewer").trim().to_ascii_lowercase().as_str() {
            "operator" => Self::Operator,
            "network_admin" | "network-admin" => Self::NetworkAdmin,
            "security_admin" | "security-admin" => Self::SecurityAdmin,
            "cluster_admin" | "cluster-admin" => Self::ClusterAdmin,
            "super_admin" | "super-admin" | "admin" => Self::SuperAdmin,
            "security_auditor" | "security-auditor" => Self::SecurityAuditor,
            _ => Self::Viewer,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Operator => "operator",
            Self::NetworkAdmin => "network_admin",
            Self::SecurityAdmin => "security_admin",
            Self::ClusterAdmin => "cluster_admin",
            Self::SuperAdmin => "super_admin",
            Self::SecurityAuditor => "security_auditor",
        }
    }

    #[allow(dead_code)]
    pub fn can_read_observability(&self) -> bool {
        true
    }

    pub fn can_read_audit(&self) -> bool {
        matches!(self, Self::SecurityAuditor | Self::SecurityAdmin | Self::SuperAdmin)
    }

    #[allow(dead_code)]
    pub fn can_manage_network(&self) -> bool {
        matches!(self, Self::NetworkAdmin | Self::ClusterAdmin | Self::SuperAdmin)
    }

    #[allow(dead_code)]
    pub fn can_execute_operations(&self) -> bool {
        matches!(
            self,
            Self::Operator | Self::NetworkAdmin | Self::SecurityAdmin | Self::ClusterAdmin | Self::SuperAdmin
        )
    }
}

/// Validates double-submit CSRF token equality for state-changing requests.
#[allow(dead_code)]
pub fn verify_xsrf_token(cookie_token: Option<&str>, header_token: Option<&str>) -> bool {
    match (cookie_token, header_token) {
        (Some(c), Some(h)) if !c.is_empty() && c == h => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewer_cannot_read_audit_or_mutate() {
        assert!(Role::Viewer.can_read_observability());
        assert!(!Role::Viewer.can_read_audit());
        assert!(!Role::Viewer.can_execute_operations());
        assert!(!Role::Viewer.can_manage_network());
    }

    #[test]
    fn security_auditor_can_read_audit_only() {
        assert!(Role::SecurityAuditor.can_read_audit());
        assert!(!Role::SecurityAuditor.can_execute_operations());
    }

    #[test]
    fn xsrf_requires_matching_non_empty_tokens() {
        assert!(verify_xsrf_token(Some("abc"), Some("abc")));
        assert!(!verify_xsrf_token(Some("abc"), Some("xyz")));
        assert!(!verify_xsrf_token(Some(""), Some("")));
        assert!(!verify_xsrf_token(None, Some("abc")));
    }
}
