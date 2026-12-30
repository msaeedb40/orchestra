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

/// Identity assigned to an eligible Kubernetes node running the Mesh Agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeIdentity {
    pub cluster_name: String,
    pub node_name: String,
    pub node_id: Uuid,
    pub spiffe_id: String,
}

/// SPIFFE-style identity assigned to a workload within a mesh cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadIdentity {
    pub cluster_name: String,
    pub namespace: String,
    pub service_account: String,
    pub spiffe_id: String,
}

/// Issues and tracks cluster, node, and workload identities across the mesh.
#[derive(Debug, Clone)]
pub struct IdentityManager {
    trust_domain: String,
    cluster_identities: HashMap<String, ClusterIdentity>,
    node_identities: HashMap<(String, String), NodeIdentity>,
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
            node_identities: HashMap::new(),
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

    /// Revokes a cluster's identity (and all node identities belonging to it) when it leaves the mesh.
    pub fn revoke_cluster_identity(&mut self, cluster_name: &str) -> Option<ClusterIdentity> {
        self.node_identities
            .retain(|(cluster, _), _| cluster != cluster_name);
        self.cluster_identities.remove(cluster_name)
    }

    /// Issues or returns the existing identity for a Mesh Agent node.
    pub fn issue_node_identity(&mut self, cluster_name: &str, node_name: &str) -> NodeIdentity {
        let key = (cluster_name.to_string(), node_name.to_string());
        self.node_identities
            .entry(key)
            .or_insert_with(|| NodeIdentity {
                cluster_name: cluster_name.to_string(),
                node_name: node_name.to_string(),
                node_id: Uuid::new_v4(),
                spiffe_id: format!(
                    "spiffe://{}/cluster/{}/node/{}",
                    self.trust_domain, cluster_name, node_name
                ),
            })
            .clone()
    }

    /// Looks up a node identity.
    pub fn get_node_identity(&self, cluster_name: &str, node_name: &str) -> Option<&NodeIdentity> {
        self.node_identities
            .get(&(cluster_name.to_string(), node_name.to_string()))
    }

    /// Revokes a node identity.
    pub fn revoke_node_identity(
        &mut self,
        cluster_name: &str,
        node_name: &str,
    ) -> Option<NodeIdentity> {
        self.node_identities
            .remove(&(cluster_name.to_string(), node_name.to_string()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_node_identity_lifecycle_and_cluster_cascade_revoke() {
        let mut mgr = IdentityManager::new("mesh.local");
        mgr.issue_cluster_identity("cluster-a");
        let n1 = mgr.issue_node_identity("cluster-a", "worker-1");
        assert_eq!(
            n1.spiffe_id,
            "spiffe://mesh.local/cluster/cluster-a/node/worker-1"
        );
        assert!(mgr.get_node_identity("cluster-a", "worker-1").is_some());

        // Re-issuing returns the exact same UUID.
        let n1_again = mgr.issue_node_identity("cluster-a", "worker-1");
        assert_eq!(n1_again.node_id, n1.node_id);

        // Revoking cluster cascades to its nodes.
        mgr.revoke_cluster_identity("cluster-a");
        assert!(mgr.get_node_identity("cluster-a", "worker-1").is_none());
    }
}
