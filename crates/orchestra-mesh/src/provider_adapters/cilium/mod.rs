//! Read-only Cilium CNI provider adapter.
//!
//! Ownership rule: must never modify Cilium-owned eBPF programs or maps.

pub mod adapter;
pub mod detector;
pub mod network;
pub mod validation;

pub use adapter::CiliumAdapter;
