//! Unified runtime provider selector supporting `containerd` (default)
//! and optional `docker` (Docker Engine).

use crate::client::DockerClient;
use crate::containerd::ContainerdRuntimeProvider;
use crate::node::DockerRuntimeProvider;
use async_trait::async_trait;
use orchestra_core::cluster::Cluster;
use orchestra_core::error::RuntimeError;
use orchestra_core::node::Node;
use orchestra_core::traits::{NodeRuntimeInfo, RuntimeProvider, RuntimeProviderKind};

/// Active Orchestra runtime provider backend.
///
/// Defaults to [`OrchestraRuntime::Containerd`]; [`OrchestraRuntime::Docker`]
/// is optional and enabled via `--runtime docker` or `ORCHESTRA_RUNTIME_PROVIDER=docker`.
#[derive(Clone)]
pub enum OrchestraRuntime {
    /// Default containerd runtime provider (`/run/containerd/containerd.sock`).
    Containerd(ContainerdRuntimeProvider),
    /// Optional Docker Engine runtime provider (Bollard).
    Docker(DockerRuntimeProvider),
}

impl OrchestraRuntime {
    /// Constructs a containerd runtime provider using local environment defaults.
    pub fn default_containerd() -> Self {
        Self::Containerd(ContainerdRuntimeProvider::default_local())
    }

    /// Constructs a runtime provider from the selected [`RuntimeProviderKind`].
    pub fn from_kind(kind: RuntimeProviderKind) -> Result<Self, RuntimeError> {
        match kind {
            RuntimeProviderKind::Containerd => Ok(Self::default_containerd()),
            RuntimeProviderKind::Docker => {
                let client = DockerClient::connect()?;
                Ok(Self::Docker(DockerRuntimeProvider::new(client)))
            }
        }
    }

    /// Resolves the runtime provider from `ORCHESTRA_RUNTIME_PROVIDER` (defaults to `containerd`).
    pub fn from_env() -> Result<Self, RuntimeError> {
        let kind = match std::env::var("ORCHESTRA_RUNTIME_PROVIDER") {
            Ok(raw) if !raw.trim().is_empty() => raw
                .parse::<RuntimeProviderKind>()
                .map_err(RuntimeError::Connection)?,
            _ => RuntimeProviderKind::Containerd,
        };
        Self::from_kind(kind)
    }

    /// Returns the kind of the active runtime provider.
    pub fn kind(&self) -> RuntimeProviderKind {
        match self {
            Self::Containerd(_) => RuntimeProviderKind::Containerd,
            Self::Docker(_) => RuntimeProviderKind::Docker,
        }
    }

    /// Removes the cluster's Docker network when running on Docker Engine.
    /// No-op for containerd.
    pub async fn remove_cluster_network(&self, cluster_name: &str) -> Result<(), RuntimeError> {
        match self {
            Self::Docker(provider) => {
                provider
                    .network_manager()
                    .remove_cluster_network(cluster_name)
                    .await
            }
            Self::Containerd(_) => Ok(()),
        }
    }
}

impl From<DockerRuntimeProvider> for OrchestraRuntime {
    fn from(provider: DockerRuntimeProvider) -> Self {
        Self::Docker(provider)
    }
}

impl From<ContainerdRuntimeProvider> for OrchestraRuntime {
    fn from(provider: ContainerdRuntimeProvider) -> Self {
        Self::Containerd(provider)
    }
}

#[async_trait]
impl RuntimeProvider for OrchestraRuntime {
    async fn create_node(&self, cluster: &Cluster, node: &Node) -> Result<String, RuntimeError> {
        match self {
            Self::Containerd(p) => p.create_node(cluster, node).await,
            Self::Docker(p) => p.create_node(cluster, node).await,
        }
    }

    async fn start_node(&self, container_id: &str) -> Result<(), RuntimeError> {
        match self {
            Self::Containerd(p) => p.start_node(container_id).await,
            Self::Docker(p) => p.start_node(container_id).await,
        }
    }

    async fn stop_node(&self, container_id: &str, timeout_secs: u32) -> Result<(), RuntimeError> {
        match self {
            Self::Containerd(p) => p.stop_node(container_id, timeout_secs).await,
            Self::Docker(p) => p.stop_node(container_id, timeout_secs).await,
        }
    }

    async fn delete_node(&self, container_id: &str) -> Result<(), RuntimeError> {
        match self {
            Self::Containerd(p) => p.delete_node(container_id).await,
            Self::Docker(p) => p.delete_node(container_id).await,
        }
    }

    async fn exec_in_node(
        &self,
        container_id: &str,
        cmd: &[&str],
    ) -> Result<(i64, String), RuntimeError> {
        match self {
            Self::Containerd(p) => p.exec_in_node(container_id, cmd).await,
            Self::Docker(p) => p.exec_in_node(container_id, cmd).await,
        }
    }

    async fn inspect_node(&self, container_id: &str) -> Result<NodeRuntimeInfo, RuntimeError> {
        match self {
            Self::Containerd(p) => p.inspect_node(container_id).await,
            Self::Docker(p) => p.inspect_node(container_id).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_runtime_provider_kind_defaults_to_containerd() {
        assert_eq!(
            RuntimeProviderKind::default(),
            RuntimeProviderKind::Containerd
        );
        assert_eq!(
            "containerd".parse::<RuntimeProviderKind>().unwrap(),
            RuntimeProviderKind::Containerd
        );
        assert_eq!(
            "docker".parse::<RuntimeProviderKind>().unwrap(),
            RuntimeProviderKind::Docker
        );
        assert!("podman".parse::<RuntimeProviderKind>().is_err());

        let rt = OrchestraRuntime::default_containerd();
        assert_eq!(rt.kind(), RuntimeProviderKind::Containerd);
    }
}

