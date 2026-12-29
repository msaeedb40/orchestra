//! Canonical BPF pin hierarchy for Orchestra Mesh.
//!
//! Layout:
//! ```text
//! /sys/fs/bpf/orchestra/mesh/
//! ├── programs/
//! ├── maps/
//! ├── links/
//! └── pins/
//! ```
//! Any path targeting `/sys/fs/bpf/cilium/` or `/sys/fs/bpf/calico/` is rejected.

use crate::error::MeshError;
use crate::provider_adapters::compatibility::{
    ORCHESTRA_MESH_BPF_ROOT, is_isolated_orchestra_bpf_path,
};
use std::fs;
use std::path::{Path, PathBuf};

pub const MESH_BPF_PROGRAMS_DIR: &str = "/sys/fs/bpf/orchestra/mesh/programs";
pub const MESH_BPF_MAPS_DIR: &str = "/sys/fs/bpf/orchestra/mesh/maps";
pub const MESH_BPF_LINKS_DIR: &str = "/sys/fs/bpf/orchestra/mesh/links";
pub const MESH_BPF_PINS_DIR: &str = "/sys/fs/bpf/orchestra/mesh/pins";

/// All subdirectories that belong exclusively to Orchestra Mesh.
pub const MESH_BPF_SUBDIRS: &[&str] = &[
    MESH_BPF_PROGRAMS_DIR,
    MESH_BPF_MAPS_DIR,
    MESH_BPF_LINKS_DIR,
    MESH_BPF_PINS_DIR,
];

/// Validates that `path` is strictly under `/sys/fs/bpf/orchestra/mesh`.
pub fn validate_mesh_pin_path(path: &str) -> Result<PathBuf, MeshError> {
    if !is_isolated_orchestra_bpf_path(path) {
        return Err(MeshError::DataplaneError(format!(
            "refusing to use BPF pin path '{path}' outside '{ORCHESTRA_MESH_BPF_ROOT}'"
        )));
    }
    Ok(PathBuf::from(path))
}

/// Returns the isolated pin path for an Orchestra Mesh eBPF program.
pub fn program_pin_path(name: &str) -> Result<PathBuf, MeshError> {
    validate_name(name)?;
    validate_mesh_pin_path(&format!("{MESH_BPF_PROGRAMS_DIR}/{name}"))
}

/// Returns the isolated pin path for an Orchestra Mesh eBPF map.
pub fn map_pin_path(name: &str) -> Result<PathBuf, MeshError> {
    validate_name(name)?;
    validate_mesh_pin_path(&format!("{MESH_BPF_MAPS_DIR}/{name}"))
}

/// Returns the isolated pin path for an Orchestra Mesh eBPF link.
pub fn link_pin_path(name: &str) -> Result<PathBuf, MeshError> {
    validate_name(name)?;
    validate_mesh_pin_path(&format!("{MESH_BPF_LINKS_DIR}/{name}"))
}

/// Ensures the Orchestra Mesh BPF pin directories exist under `base_root`
/// (defaults to `ORCHESTRA_MESH_BPF_ROOT` on production hosts).
pub fn ensure_pin_dirs_under(base_root: &Path) -> Result<(), MeshError> {
    for sub in ["programs", "maps", "links", "pins"] {
        let dir = base_root.join(sub);
        fs::create_dir_all(&dir).map_err(|e| {
            MeshError::DataplaneError(format!(
                "failed to create BPF pin dir {}: {e}",
                dir.display()
            ))
        })?;
    }
    Ok(())
}

/// Ensures `/sys/fs/bpf/orchestra/mesh/{programs,maps,links,pins}` exist on the host.
pub fn ensure_mesh_pin_dirs() -> Result<(), MeshError> {
    ensure_pin_dirs_under(Path::new(ORCHESTRA_MESH_BPF_ROOT))
}

/// Removes Orchestra-owned BPF pins under `base_root` (idempotent).
pub fn cleanup_pin_dirs_under(base_root: &Path) -> Result<usize, MeshError> {
    let mut removed = 0;
    for sub in ["programs", "maps", "links", "pins"] {
        let dir = base_root.join(sub);
        if !dir.exists() {
            continue;
        }
        let entries = fs::read_dir(&dir).map_err(|e| {
            MeshError::DataplaneError(format!(
                "failed to read BPF pin dir {}: {e}",
                dir.display()
            ))
        })?;
        for entry in entries.flatten() {
            let path = entry.path();
            let res = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            if res.is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

/// Removes Orchestra-owned BPF pins strictly under `/sys/fs/bpf/orchestra/mesh`.
/// Never touches `/sys/fs/bpf/cilium/` or `/sys/fs/bpf/calico/`.
pub fn cleanup_mesh_pin_dirs() -> Result<usize, MeshError> {
    validate_mesh_pin_path(ORCHESTRA_MESH_BPF_ROOT)?;
    cleanup_pin_dirs_under(Path::new(ORCHESTRA_MESH_BPF_ROOT))
}

fn validate_name(name: &str) -> Result<(), MeshError> {
    if name.is_empty() || name.contains('/') || name.contains("..") {
        return Err(MeshError::DataplaneError(format!(
            "invalid BPF object name '{name}'"
        )));
    }
    Ok(())
}
