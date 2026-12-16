//! Cross-cluster connection tracking state.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;

/// 5-tuple connection key for cross-cluster mesh flows.
#[derive(Debug, Clone, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConntrackKey {
    pub src_ip: IpAddr,
    pub dst_ip: IpAddr,
    pub src_port: u16,
    pub dst_port: u16,
    pub protocol: u8,
}

/// Tracked cross-cluster flow entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConntrackEntry {
    pub source_cluster: String,
    pub target_cluster: String,
    pub translated_dst_ip: IpAddr,
    pub translated_dst_port: u16,
    pub last_seen: DateTime<Utc>,
}

/// Maintains connection-tracking state for cross-cluster sessions.
#[derive(Debug, Clone, Default)]
pub struct MeshConntrack {
    entries: HashMap<ConntrackKey, ConntrackEntry>,
}

impl MeshConntrack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, key: ConntrackKey, entry: ConntrackEntry) {
        self.entries.insert(key, entry);
    }

    pub fn lookup(&self, key: &ConntrackKey) -> Option<&ConntrackEntry> {
        self.entries.get(key)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
