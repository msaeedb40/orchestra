//! Inter-cluster connectivity tracking.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Connectivity status between a pair of mesh clusters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectivityStatus {
    pub source_cluster: String,
    pub target_cluster: String,
    pub connected: bool,
    pub rtt_ms: u32,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub last_handshake_age_secs: Option<u64>,
    pub last_verified: DateTime<Utc>,
}

/// Tracks mesh connectivity links across participating clusters.
#[derive(Debug, Clone, Default)]
pub struct ConnectivityManager {
    links: HashMap<(String, String), ConnectivityStatus>,
}

impl ConnectivityManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks connectivity between two clusters as active.
    pub fn mark_connected(&mut self, source: &str, target: &str, rtt_ms: u32) {
        let key = (source.to_string(), target.to_string());
        self.links.insert(
            key,
            ConnectivityStatus {
                source_cluster: source.to_string(),
                target_cluster: target.to_string(),
                connected: true,
                rtt_ms,
                rx_bytes: 0,
                tx_bytes: 0,
                last_handshake_age_secs: None,
                last_verified: Utc::now(),
            },
        );
    }

    /// Updates WireGuard counter and handshake telemetry for a link.
    pub fn update_tunnel_stats(
        &mut self,
        source: &str,
        target: &str,
        rx_bytes: u64,
        tx_bytes: u64,
        handshake_age_secs: Option<u64>,
    ) {
        let key = (source.to_string(), target.to_string());
        let entry = self.links.entry(key).or_insert_with(|| ConnectivityStatus {
            source_cluster: source.to_string(),
            target_cluster: target.to_string(),
            connected: false,
            rtt_ms: 0,
            rx_bytes: 0,
            tx_bytes: 0,
            last_handshake_age_secs: None,
            last_verified: Utc::now(),
        });
        entry.rx_bytes = rx_bytes;
        entry.tx_bytes = tx_bytes;
        entry.last_handshake_age_secs = handshake_age_secs;
        entry.connected = matches!(handshake_age_secs, Some(secs) if secs <= 300);
        entry.last_verified = Utc::now();
    }

    /// Removes all connectivity records for a cluster.
    pub fn remove_cluster(&mut self, cluster_name: &str) {
        self.links
            .retain(|(s, t), _| s != cluster_name && t != cluster_name);
    }

    /// Clears all connectivity records.
    pub fn clear(&mut self) {
        self.links.clear();
    }

    /// Lists all connectivity links sorted by source/target.
    pub fn list(&self) -> Vec<&ConnectivityStatus> {
        let mut items: Vec<&ConnectivityStatus> = self.links.values().collect();
        items.sort_by(|a, b| {
            a.source_cluster
                .cmp(&b.source_cluster)
                .then_with(|| a.target_cluster.cmp(&b.target_cluster))
        });
        items
    }
}
