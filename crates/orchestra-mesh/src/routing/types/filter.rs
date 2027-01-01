//! Peer authentication and CIDR route filtering for Orchestra Mesh BGP.

use crate::error::MeshError;
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Per-peer BGP authentication and allowed-prefix policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerRoutePolicy {
    pub peer_cluster: String,
    pub expected_asn: u32,
    pub auth_token: Option<String>,
    /// Prefixes this peer is authorized to advertise. Empty means allow any non-overlapping CIDR.
    pub allowed_prefixes: Vec<Ipv4Net>,
}

/// Validates peer authentication and rejects unauthorized or overlapping route advertisements.
#[derive(Debug, Clone, Default)]
pub struct RouteFilter {
    policies: HashMap<String, PeerRoutePolicy>,
    /// Local Pod CIDRs that remote peers must never override or overlap.
    local_cidrs: Vec<Ipv4Net>,
}

impl RouteFilter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers local Pod CIDRs protected from overlapping remote advertisements.
    pub fn set_local_cidrs(&mut self, cidrs: Vec<Ipv4Net>) {
        self.local_cidrs = cidrs;
    }

    /// Installs or updates the policy for a BGP peer cluster.
    pub fn set_peer_policy(&mut self, policy: PeerRoutePolicy) {
        self.policies.insert(policy.peer_cluster.clone(), policy);
    }

    /// Removes the policy for a departing peer.
    pub fn remove_peer_policy(&mut self, peer_cluster: &str) {
        self.policies.remove(peer_cluster);
    }

    /// Returns the configured route policy for `peer_cluster`, if present.
    pub fn peer_policy(&self, peer_cluster: &str) -> Option<&PeerRoutePolicy> {
        self.policies.get(peer_cluster)
    }

    /// Authenticates an incoming BGP OPEN from `peer_cluster`.
    pub fn authenticate_peer(
        &self,
        peer_cluster: &str,
        asn: u32,
        auth_token: Option<&str>,
    ) -> Result<(), MeshError> {
        let policy = self.policies.get(peer_cluster).ok_or_else(|| {
            MeshError::BgpError(format!("unconfigured BGP peer '{peer_cluster}'"))
        })?;
        if policy.expected_asn != asn {
            return Err(MeshError::BgpError(format!(
                "ASN mismatch for peer '{peer_cluster}': expected {}, got {asn}",
                policy.expected_asn
            )));
        }
        if let Some(expected) = policy.auth_token.as_deref()
            && auth_token != Some(expected)
        {
            return Err(MeshError::BgpError(format!(
                "authentication failed for BGP peer '{peer_cluster}'"
            )));
        }
        Ok(())
    }

    /// Validates that `prefix` advertised by `peer_cluster` is authorized and does not
    /// overlap any local Pod CIDR or another peer's existing prefixes.
    pub fn validate_advertisement(
        &self,
        peer_cluster: &str,
        prefix: Ipv4Net,
        existing_remote_routes: &[(String, Ipv4Net)],
    ) -> Result<(), MeshError> {
        let policy = self.policies.get(peer_cluster).ok_or_else(|| {
            MeshError::BgpError(format!("unconfigured BGP peer '{peer_cluster}'"))
        })?;

        if prefix.prefix_len() == 0 {
            return Err(MeshError::BgpError(format!(
                "rejecting default route 0.0.0.0/0 advertised by '{peer_cluster}'"
            )));
        }

        for local in &self.local_cidrs {
            if cidr_overlaps(*local, prefix) {
                return Err(MeshError::CidrConflict {
                    cluster: peer_cluster.to_string(),
                    reason: format!("advertised prefix {prefix} overlaps local CIDR {local}"),
                });
            }
        }

        if !policy.allowed_prefixes.is_empty()
            && !policy.allowed_prefixes.iter().any(|allowed| {
                allowed.contains(&prefix.network()) && prefix.prefix_len() >= allowed.prefix_len()
            })
        {
            return Err(MeshError::UnauthorizedPrefix {
                peer: peer_cluster.to_string(),
                prefix: prefix.to_string(),
            });
        }

        for (other_peer, other_prefix) in existing_remote_routes {
            if other_peer != peer_cluster && cidr_overlaps(*other_prefix, prefix) {
                return Err(MeshError::CidrConflict {
                    cluster: peer_cluster.to_string(),
                    reason: format!(
                        "advertised prefix {prefix} overlaps {other_prefix} from peer '{other_peer}'"
                    ),
                });
            }
        }

        Ok(())
    }
}

fn cidr_overlaps(a: Ipv4Net, b: Ipv4Net) -> bool {
    a.contains(&b.network()) || b.contains(&a.network())
}
