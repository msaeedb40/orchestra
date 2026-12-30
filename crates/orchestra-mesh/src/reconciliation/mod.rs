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

/// Bounded exponential backoff tracker for idempotent reconciliation loops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconcileBackoff {
    pub base_secs: u64,
    pub max_secs: u64,
    pub attempts: u32,
}

impl Default for ReconcileBackoff {
    fn default() -> Self {
        Self::new(2, 120)
    }
}

impl ReconcileBackoff {
    pub fn new(base_secs: u64, max_secs: u64) -> Self {
        Self {
            base_secs: base_secs.max(1),
            max_secs: max_secs.max(base_secs.max(1)),
            attempts: 0,
        }
    }

    /// Computes the next retry delay in seconds and increments the attempt counter.
    pub fn next_delay_secs(&mut self) -> u64 {
        let shift = self.attempts.min(16);
        let delay = self
            .base_secs
            .saturating_mul(1u64 << shift)
            .min(self.max_secs);
        self.attempts = self.attempts.saturating_add(1);
        delay
    }

    /// Resets the backoff state after a successful reconciliation pass.
    pub fn reset(&mut self) {
        self.attempts = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reconcile_backoff_bounds_and_reset() {
        let mut bo = ReconcileBackoff::new(2, 30);
        assert_eq!(bo.next_delay_secs(), 2);
        assert_eq!(bo.next_delay_secs(), 4);
        assert_eq!(bo.next_delay_secs(), 8);
        assert_eq!(bo.next_delay_secs(), 16);
        assert_eq!(bo.next_delay_secs(), 30);
        assert_eq!(bo.next_delay_secs(), 30);
        bo.reset();
        assert_eq!(bo.attempts, 0);
        assert_eq!(bo.next_delay_secs(), 2);
    }
}
