//! Linux network namespace inspection helpers.

use crate::error::MeshError;
use std::fs;
use std::path::Path;

/// Lists named Linux network namespaces registered under `/var/run/netns`.
pub fn list_named_namespaces() -> Result<Vec<String>, MeshError> {
    let netns_dir = Path::new("/var/run/netns");
    if !netns_dir.exists() {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(netns_dir)
        .map_err(|e| MeshError::ProviderError(format!("failed to read /var/run/netns: {e}")))?;

    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    Ok(names)
}

/// Returns the inode identifier of the current process network namespace if available.
pub fn current_netns_id() -> Option<String> {
    fs::read_link("/proc/self/ns/net")
        .ok()
        .map(|p| p.to_string_lossy().to_string())
}
