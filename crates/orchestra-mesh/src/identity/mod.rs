//! Cluster and workload identity management for Orchestra Mesh.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Identity assigned to a participating Kubernetes cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClusterIdentity {
    pub cluster_name: String,
    pub cluster_id: Uuid,
    pub trust_domain: String,
}

/// SPIFFE-style identity assigned to a workload within a mesh cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadIdentity {
    pub cluster_name: String,
    pub namespace: String,
    pub service_account: String,
    pub spiffe_id: String,
}

/// Issues and tracks cluster and workload identities across the mesh.
#[derive(Debug, Clone)]
pub struct IdentityManager {
    trust_domain: String,
    cluster_identities: HashMap<String, ClusterIdentity>,
}

impl Default for IdentityManager {
    fn default() -> Self {
        Self::new("mesh.local")
    }
}

impl IdentityManager {
    pub fn new(trust_domain: impl Into<String>) -> Self {
        Self {
            trust_domain: trust_domain.into(),
            cluster_identities: HashMap::new(),
        }
    }

    /// Issues or returns the existing identity for a cluster.
    pub fn issue_cluster_identity(&mut self, cluster_name: &str) -> ClusterIdentity {
        self.cluster_identities
            .entry(cluster_name.to_string())
            .or_insert_with(|| ClusterIdentity {
                cluster_name: cluster_name.to_string(),
                cluster_id: Uuid::new_v4(),
                trust_domain: self.trust_domain.clone(),
            })
            .clone()
    }

    /// Revokes a cluster's identity when it leaves the mesh.
    pub fn revoke_cluster_identity(&mut self, cluster_name: &str) -> Option<ClusterIdentity> {
        self.cluster_identities.remove(cluster_name)
    }

    /// Builds a SPIFFE workload identity URI.
    pub fn workload_identity(
        &self,
        cluster_name: &str,
        namespace: &str,
        service_account: &str,
    ) -> WorkloadIdentity {
        WorkloadIdentity {
            cluster_name: cluster_name.to_string(),
            namespace: namespace.to_string(),
            service_account: service_account.to_string(),
            spiffe_id: format!(
                "spiffe://{}/cluster/{}/ns/{}/sa/{}",
                self.trust_domain, cluster_name, namespace, service_account
            ),
        }
    }

    /// Looks up a cluster identity.
    pub fn get_cluster_identity(&self, cluster_name: &str) -> Option<&ClusterIdentity> {
        self.cluster_identities.get(cluster_name)
    }
}
