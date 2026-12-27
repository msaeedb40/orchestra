//! Container runtime management supporting `containerd` (default)
//! and optional Docker Engine node containers and execution lifecycle.

pub mod client;
pub mod container;
pub mod containerd;
pub mod image;
pub mod network;
pub mod node;
pub mod provider;

pub use client::DockerClient;
pub use container::ContainerManager;
pub use containerd::{
    ContainerdRuntimeProvider, DEFAULT_CONTAINERD_NAMESPACE, DEFAULT_CONTAINERD_SOCKET,
};
pub use image::ImageManager;
pub use network::{NetworkManager, cluster_network_name};
pub use node::DockerRuntimeProvider;
pub use provider::OrchestraRuntime;
