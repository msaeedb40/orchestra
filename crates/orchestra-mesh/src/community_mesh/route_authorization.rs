//! Explicit route authorization policies controlling which prefixes may cross domains.

use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};

/// Allowlist policy governing prefix exchange between two federation domains.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainRoutePolicy {
    pub source_domain: String,
    pub target_domain: String,
    pub allowed_prefixes: Vec<Ipv4Net>,
}

/// Evaluates explicit inter-domain prefix allowlists (default-deny).
#[derive(Debug, Clone, Default)]
pub struct RouteAuthorization {
    policies: Vec<DomainRoutePolicy>,
}

impl RouteAuthorization {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_policy(&mut self, policy: DomainRoutePolicy) {
        self.policies.retain(|p| {
            !(p.source_domain == policy.source_domain && p.target_domain == policy.target_domain)
        });
        self.policies.push(policy);
    }

    /// Returns true only if an explicit policy permits `prefix` from `source` to `target`.
    pub fn is_authorized(&self, source: &str, target: &str, prefix: &Ipv4Net) -> bool {
        self.policies.iter().any(|p| {
            p.source_domain == source
                && p.target_domain == target
                && p.allowed_prefixes.iter().any(|allowed| allowed == prefix)
        })
    }
}
