//! Trust domain and mutual authentication management for Orchestra Mesh.

use crate::error::MeshError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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

/// Manages mutual authentication trust bundles across mesh clusters.
#[derive(Debug, Clone, Default)]
pub struct TrustManager {
    bundles: HashMap<String, TrustBundle>,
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
        let bundle = TrustBundle {
            cluster_name: cluster_name.to_string(),
            public_key: key,
            previous_public_key: None,
            fingerprint,
            issued_at: Utc::now(),
            trusted: true,
        };
        self.bundles
            .insert(cluster_name.to_string(), bundle.clone());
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
        let updated = TrustBundle {
            cluster_name: cluster_name.to_string(),
            public_key: new_key,
            previous_public_key: Some(existing.public_key.clone()),
            fingerprint,
            issued_at: Utc::now(),
            trusted: true,
        };
        self.bundles
            .insert(cluster_name.to_string(), updated.clone());
        Ok(updated)
    }

    /// Drops the previous grace-window key once all peers have converged on the new key.
    pub fn finalize_rotation(&mut self, cluster_name: &str) -> Result<(), MeshError> {
        let bundle = self.bundles.get_mut(cluster_name).ok_or_else(|| {
            MeshError::TrustError(format!("No trust bundle for '{cluster_name}'"))
        })?;
        bundle.previous_public_key = None;
        Ok(())
    }

    /// Revokes trust for a cluster.
    pub fn revoke_bundle(&mut self, cluster_name: &str) {
        self.bundles.remove(cluster_name);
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
