//! Error types for Orchestra Mesh.

use thiserror::Error;

/// Errors produced by Orchestra Mesh control plane, data plane, and agents.
#[derive(Debug, Error)]
pub enum MeshError {
    #[error("Mesh is not enabled")]
    NotEnabled,

    #[error("Mesh is not initialized")]
    NotInitialized,

    #[error("Cluster '{0}' is already joined to the mesh")]
    ClusterAlreadyJoined(String),

    #[error("Cluster '{0}' is not joined to the mesh")]
    ClusterNotFound(String),

    #[error("Service '{0}' not found in global registry")]
    ServiceNotFound(String),

    #[error("CIDR conflict for cluster '{cluster}': {reason}")]
    CidrConflict { cluster: String, reason: String },

    #[error("Trust/identity error: {0}")]
    TrustError(String),

    #[error("Tunnel error: {0}")]
    TunnelError(String),

    #[error("Policy denied: {0}")]
    PolicyDenied(String),

    #[error("eBPF dataplane error: {0}")]
    DataplaneError(String),

    #[error("Provider adapter error: {0}")]
    ProviderError(String),

    #[error("BGP routing error: {0}")]
    BgpError(String),

    #[error("Invalid mesh configuration: {0}")]
    InvalidConfig(String),

    #[error("Pod CIDR overlap between '{cluster_a}' and '{cluster_b}': {cidr}")]
    PodCidrOverlap {
        cluster_a: String,
        cluster_b: String,
        cidr: String,
    },

    #[error("eBPF hook conflict on interface '{interface}': {reason}")]
    EbpfHookConflict { interface: String, reason: String },

    #[error("Unauthorized prefix '{prefix}' advertised by peer '{peer}'")]
    UnauthorizedPrefix { peer: String, prefix: String },

    #[error("Provider resource conflict on '{resource}': {reason}")]
    ProviderResourceConflict { resource: String, reason: String },

    #[error("Unsupported CNI version for '{provider}': {version} ({reason})")]
    UnsupportedCniVersion {
        provider: String,
        version: String,
        reason: String,
    },

    #[error("Missing kernel capability '{capability}': {reason}")]
    MissingKernelCapability { capability: String, reason: String },
}
