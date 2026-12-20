//! Provider-neutral interface for integrating with local Kubernetes CNI providers.

use crate::error::MeshError;
use crate::provider_adapters::capabilities::ProviderCapabilities;
use crate::provider_adapters::compatibility::CompatibilityReport;
use crate::provider_adapters::network_info::NetworkInfo;
use orchestra_core::network::CniPlugin;

/// Orchestra Mesh's read-only integration contract with local CNI providers.
///
/// Implementations must never modify, replace, or take ownership of CNI-owned
/// eBPF programs, maps, service dataplanes, or network policy engines.
pub trait CniProviderAdapter: Send + Sync {
    /// Returns the CNI provider handled by this adapter.
    fn provider(&self) -> CniPlugin;

    /// Human-readable adapter name.
    fn name(&self) -> &'static str;

    /// Returns true if this CNI provider appears to be installed on the host.
    fn detect(&self) -> bool;

    /// Returns the networking capabilities reported by this provider.
    fn capabilities(&self) -> Result<ProviderCapabilities, MeshError>;

    /// Retrieves read-only Pod CIDRs, interfaces, and BPF pin metadata.
    fn network_info(&self) -> Result<NetworkInfo, MeshError>;

    /// Validates that Orchestra Mesh can coexist safely with this provider.
    fn validate_compatibility(&self) -> Result<CompatibilityReport, MeshError>;
}
