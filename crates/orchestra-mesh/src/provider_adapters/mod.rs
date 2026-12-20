//! Provider-neutral CNI adapters and Linux networking interfaces.
//!
//! Ownership rules:
//! 1. `cilium/` must never modify Cilium-owned eBPF programs or maps.
//! 2. `calico/` must never modify Calico-owned eBPF programs or maps.
//! 3. `linux/` handles Orchestra-owned Linux networking operations.
//! 4. Both provider adapters implement the same `CniProviderAdapter` interface.

pub mod calico;
pub mod capabilities;
pub mod cilium;
pub mod compatibility;
pub mod detector;
pub mod interface;
pub mod linux;
pub mod network_info;

pub use capabilities::{HostKernelCapabilities, ProviderCapabilities};
pub use compatibility::{CompatibilityIssue, CompatibilityReport, CompatibilitySeverity};
pub use detector::{CniDetectionResult, detect_provider, detect_provider_with_adapter};
pub use interface::CniProviderAdapter;
pub use network_info::{InterfaceInfo, NetworkInfo, RouteInfo};
