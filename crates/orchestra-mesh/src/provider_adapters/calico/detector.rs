//! Calico read-only detection helpers.

use std::path::Path;

/// Canonical Calico BPF filesystem root (read-only inspection only).
pub const CALICO_BPF_ROOT: &str = "/sys/fs/bpf/calico";

/// Canonical Calico runtime socket/state indicators.
pub const CALICO_STATE_PATHS: &[&str] = &[
    "/var/run/calico",
    "/sys/fs/bpf/calico",
    "/etc/calico-cni/net.d/10-calico.conflist",
];

/// Returns true if Calico indicators exist on the local host.
pub fn is_calico_installed() -> bool {
    is_calico_present_in(CALICO_STATE_PATHS)
}

/// Checks whether any of the provided Calico indicator paths exist.
pub fn is_calico_present_in(paths: &[&str]) -> bool {
    paths.iter().any(|p| Path::new(p).exists())
}
