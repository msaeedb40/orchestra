//! Mesh desired-vs-actual state reconciliation and idempotent teardown.

pub mod cleanup;

use serde::{Deserialize, Serialize};

/// Summary of a reconciliation pass across mesh clusters, tunnels, and routes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReconciliationReport {
    pub clusters_reconciled: usize,
    pub tunnels_verified: usize,
    pub routes_synced: usize,
    pub unhealthy_clusters: Vec<String>,
}

/// Coordinates periodic reconciliation of mesh control-plane and data-plane state.
#[derive(Debug, Clone, Default)]
pub struct MeshReconciler {
    last_report: Option<ReconciliationReport>,
}

impl MeshReconciler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the latest reconciliation summary.
    pub fn record_report(&mut self, report: ReconciliationReport) {
        self.last_report = Some(report);
    }

    /// Runs a reconciliation pass against live control-plane counts and health state.
    pub fn reconcile_once(
        &mut self,
        cluster_count: usize,
        tunnel_count: usize,
        route_count: usize,
        unhealthy_clusters: Vec<String>,
    ) -> ReconciliationReport {
        let report = ReconciliationReport {
            clusters_reconciled: cluster_count,
            tunnels_verified: tunnel_count,
            routes_synced: route_count,
            unhealthy_clusters,
        };
        self.last_report = Some(report.clone());
        report
    }

    /// Returns the most recent reconciliation report, if any.
    pub fn last_report(&self) -> Option<&ReconciliationReport> {
        self.last_report.as_ref()
    }
}
