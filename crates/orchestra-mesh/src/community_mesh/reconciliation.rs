//! Idempotent reconciliation summary for optional Community Mesh federation.

use super::federation::FederationCoordinator;
use serde::{Deserialize, Serialize};

/// Snapshot of a federation reconciliation pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationReconciliationReport {
    pub enabled: bool,
    pub domains_count: usize,
    pub gateways_count: usize,
    pub cross_domain_routes: usize,
}

/// Reconciles federation state without affecting core Orchestra Mesh resources.
pub fn reconcile_federation(coordinator: &FederationCoordinator) -> FederationReconciliationReport {
    FederationReconciliationReport {
        enabled: coordinator.is_enabled(),
        domains_count: coordinator.domains.len(),
        gateways_count: coordinator.gateways.len(),
        cross_domain_routes: coordinator.router.list().len(),
    }
}
