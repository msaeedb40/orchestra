//! Default `containerd` runtime provider implementing [`RuntimeProvider`].
//!
//! Uses `ctr` against `/run/containerd/containerd.sock` (or `CONTAINERD_SOCKET`)
//! so Orchestra runs with containerd by default without requiring Docker Engine.

use async_trait::async_trait;
use orchestra_core::cluster::Cluster;
use orchestra_core::error::RuntimeError;
use orchestra_core::node::Node;
use orchestra_core::traits::{NodeRuntimeInfo, RuntimeProvider};
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::{debug, info};

/// Default Unix socket path for containerd.
pub const DEFAULT_CONTAINERD_SOCKET: &str = "/run/containerd/containerd.sock";

/// Default containerd namespace used for Orchestra-managed node containers.
pub const DEFAULT_CONTAINERD_NAMESPACE: &str = "orchestra";

/// Implementation of [`RuntimeProvider`] backed by `containerd`.
#[derive(Debug, Clone)]
pub struct ContainerdRuntimeProvider {
    socket_path: PathBuf,
    namespace: String,
}

impl ContainerdRuntimeProvider {
    /// Creates a new `ContainerdRuntimeProvider` targeting the given socket and namespace.
    pub fn new(socket_path: impl Into<PathBuf>, namespace: impl Into<String>) -> Self {
        Self {
            socket_path: socket_path.into(),
            namespace: namespace.into(),
        }
    }

    /// Creates a provider using `CONTAINERD_SOCKET` (default `/run/containerd/containerd.sock`)
    /// and `CONTAINERD_NAMESPACE` (default `orchestra`).
    pub fn default_local() -> Self {
        let socket_path = std::env::var("CONTAINERD_SOCKET")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_CONTAINERD_SOCKET.to_string());
        let namespace = std::env::var("CONTAINERD_NAMESPACE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_CONTAINERD_NAMESPACE.to_string());
        Self::new(socket_path, namespace)
    }

    /// Returns the configured containerd Unix socket path.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Returns the configured containerd namespace.
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// Returns `true` if the configured containerd socket exists on disk.
    pub fn is_available(&self) -> bool {
        self.socket_path.exists()
    }

    fn run_ctr(&self, args: &[&str]) -> Result<(i64, String), RuntimeError> {
        let addr = self.socket_path.to_string_lossy();
        let output = Command::new("ctr")
            .arg("--address")
            .arg(addr.as_ref())
            .arg("--namespace")
            .arg(&self.namespace)
            .args(args)
            .output()
            .map_err(|e| {
                RuntimeError::Connection(format!(
                    "failed to invoke ctr against containerd socket '{}': {e}",
                    self.socket_path.display()
                ))
            })?;

        let code = output.status.code().unwrap_or(-1) as i64;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let combined = if stderr.is_empty() {
            stdout.into_owned()
        } else if stdout.is_empty() {
            stderr.into_owned()
        } else {
            format!("{stdout}\n{stderr}")
        };
        Ok((code, combined))
    }

    fn ensure_image(&self, image: &str) -> Result<(), RuntimeError> {
        let (code, _) = self.run_ctr(&["images", "ls", "-q", &format!("name=={image}")])?;
        if code == 0 {
            return Ok(());
        }
        let (pull_code, out) = self.run_ctr(&["images", "pull", image])?;
        if pull_code != 0 {
            return Err(RuntimeError::Container(format!(
                "containerd image pull failed for '{image}': {out}"
            )));
        }
        Ok(())
    }
}

#[async_trait]
impl RuntimeProvider for ContainerdRuntimeProvider {
    async fn create_node(&self, cluster: &Cluster, node: &Node) -> Result<String, RuntimeError> {
        let container_id = format!("{}-{}", cluster.name(), node.name);
        let image = &cluster.spec.node_image;
        self.ensure_image(image)?;

        let (code, out) = self.run_ctr(&["containers", "create", image, &container_id])?;
        if code != 0 && !out.contains("already exists") {
            return Err(RuntimeError::Container(format!(
                "containerd create failed for '{container_id}': {out}"
            )));
        }

        info!(
            node = %node.name,
            role = %node.role,
            container_id = %container_id,
            socket = %self.socket_path.display(),
            namespace = %self.namespace,
            "Node container provisioned via containerd"
        );
        Ok(container_id)
    }

    async fn start_node(&self, container_id: &str) -> Result<(), RuntimeError> {
        let (code, out) = self.run_ctr(&["task", "start", "-d", container_id])?;
        if code != 0 && !out.contains("already exists") {
            return Err(RuntimeError::Container(format!(
                "containerd task start failed for '{container_id}': {out}"
            )));
        }
        Ok(())
    }

    async fn stop_node(&self, container_id: &str, _timeout_secs: u32) -> Result<(), RuntimeError> {
        let (code, out) = self.run_ctr(&["task", "kill", "--signal", "SIGTERM", container_id])?;
        if code != 0 && !out.contains("not found") {
            return Err(RuntimeError::Container(format!(
                "containerd task stop failed for '{container_id}': {out}"
            )));
        }
        Ok(())
    }

    async fn delete_node(&self, container_id: &str) -> Result<(), RuntimeError> {
        let _ = self.run_ctr(&["task", "delete", "-f", container_id]);
        let (code, out) = self.run_ctr(&["containers", "rm", container_id])?;
        if code != 0 && !out.contains("not found") {
            return Err(RuntimeError::Container(format!(
                "containerd remove failed for '{container_id}': {out}"
            )));
        }
        Ok(())
    }

    async fn exec_in_node(
        &self,
        container_id: &str,
        cmd: &[&str],
    ) -> Result<(i64, String), RuntimeError> {
        let exec_id = format!("exec-{}", uuid::Uuid::new_v4());
        let mut args = vec!["task", "exec", "--exec-id", &exec_id, container_id];
        args.extend_from_slice(cmd);
        self.run_ctr(&args)
    }

    async fn inspect_node(&self, container_id: &str) -> Result<NodeRuntimeInfo, RuntimeError> {
        debug!(container_id, socket = %self.socket_path.display(), "Inspecting containerd node");
        let (code, out) = self.run_ctr(&["task", "ls"])?;
        if code != 0 {
            return Err(RuntimeError::Container(format!(
                "containerd task ls failed while inspecting '{container_id}': {out}"
            )));
        }

        let mut is_running = false;
        let mut host_pid = None;
        for line in out.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 3 && cols[0] == container_id {
                host_pid = cols[1].parse::<u32>().ok().filter(|&p| p > 0);
                is_running = cols[2].eq_ignore_ascii_case("RUNNING");
                break;
            }
        }

        Ok(NodeRuntimeInfo {
            container_id: container_id.to_string(),
            is_running,
            host_pid,
            ip_address: None,
            port_mappings: Vec::new(),
        })
    }
}

