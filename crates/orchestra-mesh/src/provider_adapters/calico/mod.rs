//! Read-only Calico CNI provider adapter.
//!
//! Ownership rule: must never modify Calico-owned eBPF programs or maps.

pub mod adapter;
pub mod detector;
pub mod network;
pub mod validation;

pub use adapter::CalicoAdapter;
