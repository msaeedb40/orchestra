//! External provider-managed mesh domain types (Cilium Cluster Mesh, Calico/Tigera).

use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};

/// Provider type owning an external federated mesh domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeshDomainProvider {
    CiliumClusterMesh,
    CalicoMultiCluster,
    External,
}

/// Represents a provider-managed mesh domain participating in optional federation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshDomain {
    pub name: String,
    pub provider: MeshDomainProvider,
    pub owned_cidrs: Vec<Ipv4Net>,
    pub vrf_table: u32,
}
