//! Cross-cluster namespace and service-level access policy enforcement.

use crate::error::MeshError;
use serde::{Deserialize, Serialize};

/// Action taken by a mesh access policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolicyAction {
    Allow,
    Deny,
}

/// Cross-cluster access policy rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshAccessPolicy {
    pub name: String,
    pub source_cluster: Option<String>,
    pub source_namespace: String,
    pub target_cluster: Option<String>,
    pub target_namespace: String,
    pub target_service: Option<String>,
    pub action: PolicyAction,
}

/// Evaluates cross-cluster communication policies.
#[derive(Debug, Clone)]
pub struct PolicyManager {
    default_action: PolicyAction,
    policies: Vec<MeshAccessPolicy>,
}

impl Default for PolicyManager {
    fn default() -> Self {
        Self::new(PolicyAction::Deny)
    }
}

impl PolicyManager {
    pub fn new(default_action: PolicyAction) -> Self {
        Self {
            default_action,
            policies: Vec::new(),
        }
    }

    /// Returns the default policy action applied when no explicit rule matches.
    pub fn default_action(&self) -> PolicyAction {
        self.default_action
    }

    /// Evaluates cross-cluster policy while also enforcing that the target service
    /// is explicitly exported before authorizing access.
    pub fn authorize_exported(
        &self,
        source_cluster: &str,
        source_namespace: &str,
        target_cluster: &str,
        target_namespace: &str,
        target_service: &str,
        is_exported: bool,
    ) -> Result<(), MeshError> {
        if !is_exported {
            return Err(MeshError::PolicyDenied(format!(
                "Default deny (unexported service): {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}"
            )));
        }
        self.authorize(
            source_cluster,
            source_namespace,
            target_cluster,
            target_namespace,
            target_service,
        )
    }

    /// Adds or replaces a policy rule by name.
    pub fn add_policy(&mut self, policy: MeshAccessPolicy) {
        self.policies.retain(|p| p.name != policy.name);
        self.policies.push(policy);
    }

    /// Removes a policy rule by name.
    pub fn remove_policy(&mut self, name: &str) {
        self.policies.retain(|p| p.name != name);
    }

    /// Evaluates whether cross-cluster traffic is permitted.
    pub fn authorize(
        &self,
        source_cluster: &str,
        source_namespace: &str,
        target_cluster: &str,
        target_namespace: &str,
        target_service: &str,
    ) -> Result<(), MeshError> {
        for rule in &self.policies {
            let src_cluster_match = rule
                .source_cluster
                .as_deref()
                .is_none_or(|c| c == source_cluster || c == "*");
            let dst_cluster_match = rule
                .target_cluster
                .as_deref()
                .is_none_or(|c| c == target_cluster || c == "*");
            let src_ns_match =
                rule.source_namespace == source_namespace || rule.source_namespace == "*";
            let dst_ns_match =
                rule.target_namespace == target_namespace || rule.target_namespace == "*";
            let svc_match = rule
                .target_service
                .as_deref()
                .is_none_or(|s| s == target_service || s == "*");

            if src_cluster_match && dst_cluster_match && src_ns_match && dst_ns_match && svc_match {
                return match rule.action {
                    PolicyAction::Allow => Ok(()),
                    PolicyAction::Deny => Err(MeshError::PolicyDenied(format!(
                        "Denied by policy '{}': {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}",
                        rule.name
                    ))),
                };
            }
        }

        match self.default_action {
            PolicyAction::Allow => Ok(()),
            PolicyAction::Deny => Err(MeshError::PolicyDenied(format!(
                "Default deny: {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}"
            ))),
        }
    }

    /// Lists all configured access policies.
    pub fn list(&self) -> &[MeshAccessPolicy] {
        &self.policies
    }
}
