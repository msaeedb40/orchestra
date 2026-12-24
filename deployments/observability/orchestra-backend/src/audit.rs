use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: Uuid,
    pub request_id: String,
    pub actor_id: String,
    pub actor_role: String,
    pub action: String,
    pub resource_type: String,
    pub resource_id: Option<String>,
    pub outcome: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct AuditLog {
    entries: Arc<RwLock<VecDeque<AuditEntry>>>,
    max_entries: usize,
}

impl AuditLog {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: Arc::new(RwLock::new(VecDeque::with_capacity(max_entries.min(256)))),
            max_entries: max_entries.max(16),
        }
    }

    pub async fn record(
        &self,
        request_id: impl Into<String>,
        actor_id: impl Into<String>,
        actor_role: impl Into<String>,
        action: impl Into<String>,
        resource_type: impl Into<String>,
        resource_id: Option<String>,
        outcome: impl Into<String>,
    ) {
        let entry = AuditEntry {
            id: Uuid::new_v4(),
            request_id: request_id.into(),
            actor_id: actor_id.into(),
            actor_role: actor_role.into(),
            action: action.into(),
            resource_type: resource_type.into(),
            resource_id,
            outcome: outcome.into(),
            created_at: Utc::now(),
        };

        let mut guard = self.entries.write().await;
        if guard.len() >= self.max_entries {
            guard.pop_front();
        }
        guard.push_back(entry);
    }

    pub async fn recent(&self, limit: usize) -> Vec<AuditEntry> {
        let guard = self.entries.read().await;
        guard.iter().rev().take(limit).cloned().collect()
    }
}
