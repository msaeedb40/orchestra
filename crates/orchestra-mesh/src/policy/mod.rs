//! Cross-cluster namespace and service-level access policy enforcement.

use crate::error::MeshError;
use serde::{Deserialize, Serialize};

/// Action taken by a mesh access policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolicyAction {
    Allow,
    Deny,
}

/// Structured policy evaluation result for auditing and debugging telemetry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyDecision {
    pub action: PolicyAction,
    pub matched_rule: Option<String>,
    pub source_cluster: String,
    pub source_namespace: String,
    pub target_cluster: String,
    pub target_namespace: String,
    pub target_service: String,
    pub reason: String,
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

    /// Evaluates cross-cluster policy requiring **both** explicit service export
    /// and explicit consumer import before authorizing access.
    #[allow(clippy::too_many_arguments)]
    pub fn authorize_exported_and_imported(
        &self,
        source_cluster: &str,
        source_namespace: &str,
        target_cluster: &str,
        target_namespace: &str,
        target_service: &str,
        is_exported: bool,
        is_imported: bool,
    ) -> Result<PolicyDecision, MeshError> {
        if !is_exported {
            return Err(MeshError::PolicyDenied(format!(
                "Default deny (unexported service): {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}"
            )));
        }
        if !is_imported {
            return Err(MeshError::PolicyDenied(format!(
                "Default deny (unimported service): {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}"
            )));
        }
        let decision = self.authorize_with_decision(
            source_cluster,
            source_namespace,
            target_cluster,
            target_namespace,
            target_service,
        );
        match decision.action {
            PolicyAction::Allow => Ok(decision),
            PolicyAction::Deny => Err(MeshError::PolicyDenied(decision.reason)),
        }
    }

    /// Evaluates policy and returns a structured [`PolicyDecision`] for telemetry/auditing.
    pub fn authorize_with_decision(
        &self,
        source_cluster: &str,
        source_namespace: &str,
        target_cluster: &str,
        target_namespace: &str,
        target_service: &str,
    ) -> PolicyDecision {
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
                let reason = match rule.action {
                    PolicyAction::Allow => format!(
                        "Allowed by policy '{}': {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}",
                        rule.name
                    ),
                    PolicyAction::Deny => format!(
                        "Denied by policy '{}': {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}",
                        rule.name
                    ),
                };
                return PolicyDecision {
                    action: rule.action,
                    matched_rule: Some(rule.name.clone()),
                    source_cluster: source_cluster.to_string(),
                    source_namespace: source_namespace.to_string(),
                    target_cluster: target_cluster.to_string(),
                    target_namespace: target_namespace.to_string(),
                    target_service: target_service.to_string(),
                    reason,
                };
            }
        }

        let reason = match self.default_action {
            PolicyAction::Allow => format!(
                "Default allow: {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}"
            ),
            PolicyAction::Deny => format!(
                "Default deny: {source_cluster}/{source_namespace} -> {target_cluster}/{target_namespace}/{target_service}"
            ),
        };
        PolicyDecision {
            action: self.default_action,
            matched_rule: None,
            source_cluster: source_cluster.to_string(),
            source_namespace: source_namespace.to_string(),
            target_cluster: target_cluster.to_string(),
            target_namespace: target_namespace.to_string(),
            target_service: target_service.to_string(),
            reason,
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_export_import_gating_and_structured_decision() {
        let mut pm = PolicyManager::default();
        pm.add_policy(MeshAccessPolicy {
            name: "allow-checkout".to_string(),
            source_cluster: Some("cluster-a".to_string()),
            source_namespace: "frontend".to_string(),
            target_cluster: Some("cluster-b".to_string()),
            target_namespace: "payments".to_string(),
            target_service: Some("checkout".to_string()),
            action: PolicyAction::Allow,
        });

        // Unexported denied.
        assert!(
            pm.authorize_exported_and_imported(
                "cluster-a",
                "frontend",
                "cluster-b",
                "payments",
                "checkout",
                false,
                true
            )
            .is_err()
        );
        // Unimported denied.
        assert!(
            pm.authorize_exported_and_imported(
                "cluster-a",
                "frontend",
                "cluster-b",
                "payments",
                "checkout",
                true,
                false
            )
            .is_err()
        );
        // Both exported & imported + rule match -> Allow with matched rule name.
        let decision = pm
            .authorize_exported_and_imported(
                "cluster-a",
                "frontend",
                "cluster-b",
                "payments",
                "checkout",
                true,
                true,
            )
            .unwrap();
        assert_eq!(decision.action, PolicyAction::Allow);
        assert_eq!(decision.matched_rule.as_deref(), Some("allow-checkout"));

        // Non-matching service -> default Deny with matched_rule = None.
        let denied =
            pm.authorize_with_decision("cluster-a", "frontend", "cluster-b", "payments", "admin");
        assert_eq!(denied.action, PolicyAction::Deny);
        assert!(denied.matched_rule.is_none());
    }
}
