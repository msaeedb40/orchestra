//! Inter-cluster tunnel encryption (WireGuard).

use serde::{Deserialize, Serialize};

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
