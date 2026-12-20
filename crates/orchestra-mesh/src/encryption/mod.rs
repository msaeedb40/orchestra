//! Inter-cluster tunnel encryption (WireGuard).

use crate::error::MeshError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::process::{Command, Stdio};

/// Encryption algorithm used for inter-cluster mesh tunnels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EncryptionMode {
    #[default]
    WireGuard,
}

/// WireGuard peer key metadata for encrypted inter-cluster tunnels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireGuardPeerConfig {
    pub cluster_name: String,
    pub public_key: String,
    pub allowed_cidr: String,
}

/// X25519 keypair used by an Orchestra Mesh WireGuard interface.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireGuardKeyPair {
    pub private_key: String,
    pub public_key: String,
    pub generated_at: DateTime<Utc>,
    pub rotation_count: u32,
}

impl WireGuardKeyPair {
    /// Generates a new WireGuard keypair using `wg genkey` and `wg pubkey`.
    pub fn generate_with_wg() -> Result<Self, MeshError> {
        let priv_out = Command::new("wg")
            .arg("genkey")
            .output()
            .map_err(|e| MeshError::TunnelError(format!("failed to invoke wg genkey: {e}")))?;
        if !priv_out.status.success() {
            return Err(MeshError::TunnelError(
                "wg genkey exited with non-zero status".to_string(),
            ));
        }
        let private_key = String::from_utf8_lossy(&priv_out.stdout).trim().to_string();

        let mut pub_child = Command::new("wg")
            .arg("pubkey")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| MeshError::TunnelError(format!("failed to invoke wg pubkey: {e}")))?;
        if let Some(stdin) = pub_child.stdin.as_mut() {
            stdin
                .write_all(private_key.as_bytes())
                .map_err(|e| MeshError::TunnelError(format!("failed to pipe key to wg pubkey: {e}")))?;
        }
        let pub_out = pub_child
            .wait_with_output()
            .map_err(|e| MeshError::TunnelError(format!("failed waiting on wg pubkey: {e}")))?;
        if !pub_out.status.success() {
            return Err(MeshError::TunnelError(
                "wg pubkey exited with non-zero status".to_string(),
            ));
        }
        let public_key = String::from_utf8_lossy(&pub_out.stdout).trim().to_string();

        Ok(Self {
            private_key,
            public_key,
            generated_at: Utc::now(),
            rotation_count: 0,
        })
    }

    /// Generates a rotated keypair, incrementing `rotation_count`.
    pub fn rotate_with_wg(&self) -> Result<Self, MeshError> {
        let mut next = Self::generate_with_wg()?;
        next.rotation_count = self.rotation_count + 1;
        Ok(next)
    }
}

/// Telemetry counters reported by WireGuard for a single peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireGuardPeerStats {
    pub public_key: String,
    pub endpoint: Option<String>,
    pub allowed_ips: Vec<String>,
    /// Unix epoch seconds of the most recent handshake (0 if never completed).
    pub last_handshake_epoch: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub persistent_keepalive: Option<u16>,
}

impl WireGuardPeerStats {
    /// Returns the age of the last handshake in seconds relative to `now_epoch`,
    /// or `None` if no handshake has ever completed.
    pub fn handshake_age_secs(&self, now_epoch: u64) -> Option<u64> {
        if self.last_handshake_epoch == 0 {
            return None;
        }
        Some(now_epoch.saturating_sub(self.last_handshake_epoch))
    }
}
