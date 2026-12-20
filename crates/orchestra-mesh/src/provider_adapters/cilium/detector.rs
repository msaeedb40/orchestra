//! Cilium read-only detection helpers.

use std::path::Path;

/// Canonical Cilium BPF filesystem root (read-only inspection only).
pub const CILIUM_BPF_ROOT: &str = "/sys/fs/bpf/cilium";

/// Canonical Cilium runtime socket/state indicators.
pub const CILIUM_STATE_PATHS: &[&str] = &[
    "/var/run/cilium/cilium.sock",
    "/sys/fs/bpf/cilium",
    "/etc/cni/net.d/05-cilium.conflist",
];

/// Returns true if Cilium indicators exist on the local host.
pub fn is_cilium_installed() -> bool {
    is_cilium_present_in(CILIUM_STATE_PATHS)
}

/// Checks whether any of the provided Cilium indicator paths exist.
pub fn is_cilium_present_in(paths: &[&str]) -> bool {
    paths.iter().any(|p| Path::new(p).exists())
}
