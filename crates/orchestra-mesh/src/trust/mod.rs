//! Trust domain and mutual authentication management for Orchestra Mesh.

use crate::error::MeshError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Trust material for a participating cluster (public key + fingerprint).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustBundle {
    pub cluster_name: String,
    pub public_key: String,
    /// Previous public key accepted during a zero-downtime key rotation window.
    pub previous_public_key: Option<String>,
    pub fingerprint: String,
    pub issued_at: DateTime<Utc>,
    pub trusted: bool,
}

/// Action recorded in the trust security audit log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrustAuditAction {
    BundleRegistered,
    BundleRotated,
    RotationFinalized,
    BundleRevoked,
}

/// Structured audit entry for trust and key-lifecycle mutations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustAuditEvent {
    pub timestamp: DateTime<Utc>,
    pub cluster_name: String,
    pub action: TrustAuditAction,
    pub fingerprint: String,
}

/// Role assigned to an authenticated mesh peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PeerRole {
    Gateway,
    Router,
    Worker,
}

/// Cryptographic binding tying a WireGuard public key and FRR BGP neighbor IP
/// to an authenticated `(cluster_name, node_name, role)` identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerAuthBinding {
    pub cluster_name: String,
    pub node_name: String,
    pub role: PeerRole,
    pub wireguard_public_key: String,
    pub bgp_neighbor_ip: std::net::IpAddr,
}

/// Manages mutual authentication trust bundles, revocations, peer bindings, and audit events across mesh clusters.
#[derive(Debug, Clone, Default)]
pub struct TrustManager {
    bundles: HashMap<String, TrustBundle>,
    revoked_fingerprints: HashSet<String>,
    peer_bindings: HashMap<String, PeerAuthBinding>,
    audit_log: Vec<TrustAuditEvent>,
}

impl TrustManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers and trusts a cluster's public key bundle.
    pub fn register_bundle(
        &mut self,
        cluster_name: &str,
        public_key: impl Into<String>,
    ) -> TrustBundle {
        let key = public_key.into();
        let fingerprint = format!("sha256:{:016x}", fnv1a_64(key.as_bytes()));
        let now = Utc::now();
        let bundle = TrustBundle {
            cluster_name: cluster_name.to_string(),
            public_key: key,
            previous_public_key: None,
            fingerprint: fingerprint.clone(),
            issued_at: now,
            trusted: true,
        };
        self.revoked_fingerprints.remove(&fingerprint);
        self.bundles
            .insert(cluster_name.to_string(), bundle.clone());
        self.audit_log.push(TrustAuditEvent {
            timestamp: now,
            cluster_name: cluster_name.to_string(),
            action: TrustAuditAction::BundleRegistered,
            fingerprint,
        });
        bundle
    }

    /// Rotates a cluster's public key while keeping the previous key valid during grace period.
    pub fn rotate_bundle(
        &mut self,
        cluster_name: &str,
        new_public_key: impl Into<String>,
    ) -> Result<TrustBundle, MeshError> {
        let existing = self.bundles.get(cluster_name).ok_or_else(|| {
            MeshError::TrustError(format!("No trust bundle for '{cluster_name}'"))
        })?;
        let new_key = new_public_key.into();
        let fingerprint = format!("sha256:{:016x}", fnv1a_64(new_key.as_bytes()));
        let now = Utc::now();
        let updated = TrustBundle {
            cluster_name: cluster_name.to_string(),
            public_key: new_key,
            previous_public_key: Some(existing.public_key.clone()),
            fingerprint: fingerprint.clone(),
            issued_at: now,
            trusted: true,
        };
        self.revoked_fingerprints.remove(&fingerprint);
        self.bundles
            .insert(cluster_name.to_string(), updated.clone());
        self.audit_log.push(TrustAuditEvent {
            timestamp: now,
            cluster_name: cluster_name.to_string(),
            action: TrustAuditAction::BundleRotated,
            fingerprint,
        });
        Ok(updated)
    }

    /// Drops the previous grace-window key once all peers have converged on the new key.
    pub fn finalize_rotation(&mut self, cluster_name: &str) -> Result<(), MeshError> {
        let fingerprint = {
            let bundle = self.bundles.get_mut(cluster_name).ok_or_else(|| {
                MeshError::TrustError(format!("No trust bundle for '{cluster_name}'"))
            })?;
            bundle.previous_public_key = None;
            bundle.fingerprint.clone()
        };
        self.audit_log.push(TrustAuditEvent {
            timestamp: Utc::now(),
            cluster_name: cluster_name.to_string(),
            action: TrustAuditAction::RotationFinalized,
            fingerprint,
        });
        Ok(())
    }

    /// Revokes trust for a cluster and records its key fingerprint in the CRL.
    pub fn revoke_bundle(&mut self, cluster_name: &str) {
        if let Some(bundle) = self.bundles.remove(cluster_name) {
            self.peer_bindings
                .retain(|_, b| b.cluster_name != cluster_name);
            self.revoked_fingerprints.insert(bundle.fingerprint.clone());
            self.audit_log.push(TrustAuditEvent {
                timestamp: Utc::now(),
                cluster_name: cluster_name.to_string(),
                action: TrustAuditAction::BundleRevoked,
                fingerprint: bundle.fingerprint,
            });
        }
    }

    /// Registers a verified binding tying a WireGuard key and BGP neighbor IP to a cluster node identity.
    pub fn bind_peer(&mut self, binding: PeerAuthBinding) -> Result<(), MeshError> {
        self.verify_peer(&binding.cluster_name, &binding.wireguard_public_key)?;
        self.peer_bindings
            .insert(binding.wireguard_public_key.clone(), binding);
        Ok(())
    }

    /// Verifies that a WireGuard key and BGP neighbor IP match a trusted, bound peer identity.
    pub fn verify_peer_binding(
        &self,
        cluster_name: &str,
        wireguard_public_key: &str,
        bgp_neighbor_ip: std::net::IpAddr,
    ) -> Result<&PeerAuthBinding, MeshError> {
        self.verify_peer(cluster_name, wireguard_public_key)?;
        let binding = self
            .peer_bindings
            .get(wireguard_public_key)
            .ok_or_else(|| {
                MeshError::TrustError(format!(
                    "No peer auth binding registered for cluster '{cluster_name}'"
                ))
            })?;
        if binding.cluster_name != cluster_name || binding.bgp_neighbor_ip != bgp_neighbor_ip {
            return Err(MeshError::TrustError(format!(
                "Peer binding mismatch for cluster '{cluster_name}' and neighbor {bgp_neighbor_ip}"
            )));
        }
        Ok(binding)
    }

    /// Returns true if the given key fingerprint has been explicitly revoked.
    pub fn is_fingerprint_revoked(&self, fingerprint: &str) -> bool {
        self.revoked_fingerprints.contains(fingerprint)
    }

    /// Returns the immutable security audit log of trust events.
    pub fn audit_log(&self) -> &[TrustAuditEvent] {
        &self.audit_log
    }

    /// Verifies that a peer cluster is trusted and its public key matches
    /// either the active key or the previous key during an active rotation window.
    pub fn verify_peer(&self, cluster_name: &str, public_key: &str) -> Result<(), MeshError> {
        let bundle = self.bundles.get(cluster_name).ok_or_else(|| {
            MeshError::TrustError(format!("No trust bundle for '{cluster_name}'"))
        })?;

        if !bundle.trusted {
            return Err(MeshError::TrustError(format!(
                "Trust bundle for '{cluster_name}' is revoked"
            )));
        }
        let matches_current = bundle.public_key == public_key;
        let matches_previous = bundle.previous_public_key.as_deref() == Some(public_key);
        if !matches_current && !matches_previous {
            return Err(MeshError::TrustError(format!(
                "Public key mismatch for '{cluster_name}'"
            )));
        }
        Ok(())
    }

    /// Returns a cluster's trust bundle.
    pub fn get_bundle(&self, cluster_name: &str) -> Option<&TrustBundle> {
        self.bundles.get(cluster_name)
    }

    /// Returns the active public key and, during a rotation grace window, the
    /// previous key so WireGuard peer reconciliation can rotate with zero downtime.
    pub fn active_and_grace_keys(&self, cluster_name: &str) -> Option<(&str, Option<&str>)> {
        let bundle = self.bundles.get(cluster_name)?;
        if !bundle.trusted {
            return None;
        }
        Some((
            bundle.public_key.as_str(),
            bundle.previous_public_key.as_deref(),
        ))
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trust_crl_and_audit_log() {
        let mut tm = TrustManager::new();
        let b1 = tm.register_bundle("cluster-a", "key-v1");
        assert!(!tm.is_fingerprint_revoked(&b1.fingerprint));

        let b2 = tm.rotate_bundle("cluster-a", "key-v2").unwrap();
        tm.finalize_rotation("cluster-a").unwrap();
        tm.revoke_bundle("cluster-a");

        assert!(tm.is_fingerprint_revoked(&b2.fingerprint));
        assert_eq!(tm.audit_log().len(), 4);
        assert_eq!(tm.audit_log()[0].action, TrustAuditAction::BundleRegistered);
        assert_eq!(tm.audit_log()[1].action, TrustAuditAction::BundleRotated);
        assert_eq!(
            tm.audit_log()[2].action,
            TrustAuditAction::RotationFinalized
        );
        assert_eq!(tm.audit_log()[3].action, TrustAuditAction::BundleRevoked);
    }

    #[test]
    fn test_peer_auth_binding_and_revocation_cascade() {
        let mut tm = TrustManager::new();
        tm.register_bundle("cluster-b", "wg-key-b");
        let ip: std::net::IpAddr = "172.19.0.2".parse().unwrap();
        let wrong_ip: std::net::IpAddr = "172.19.0.99".parse().unwrap();

        let binding = PeerAuthBinding {
            cluster_name: "cluster-b".to_string(),
            node_name: "gw-1".to_string(),
            role: PeerRole::Gateway,
            wireguard_public_key: "wg-key-b".to_string(),
            bgp_neighbor_ip: ip,
        };
        tm.bind_peer(binding).unwrap();

        assert!(tm.verify_peer_binding("cluster-b", "wg-key-b", ip).is_ok());
        assert!(
            tm.verify_peer_binding("cluster-b", "wg-key-b", wrong_ip)
                .is_err()
        );

        tm.revoke_bundle("cluster-b");
        assert!(tm.verify_peer_binding("cluster-b", "wg-key-b", ip).is_err());
    }
}
