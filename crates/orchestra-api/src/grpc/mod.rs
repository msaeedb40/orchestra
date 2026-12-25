//! gRPC service definitions re-exported from generated Protobuf contracts.

pub use crate::v1::cluster::cluster_service_client::ClusterServiceClient;
pub use crate::v1::cluster::cluster_service_server::{ClusterService, ClusterServiceServer};
pub use crate::v1::ebpf::ebpf_service_client::EbpfServiceClient;
pub use crate::v1::ebpf::ebpf_service_server::{EbpfService, EbpfServiceServer};
pub use crate::v1::mesh::mesh_service_client::MeshServiceClient;
pub use crate::v1::mesh::mesh_service_server::{MeshService, MeshServiceServer};
pub use crate::v1::network::network_service_client::NetworkServiceClient;
pub use crate::v1::network::network_service_server::{NetworkService, NetworkServiceServer};
pub use crate::v1::node::node_service_client::NodeServiceClient;
pub use crate::v1::node::node_service_server::{NodeService, NodeServiceServer};
pub use crate::v1::system::system_service_client::SystemServiceClient;
pub use crate::v1::system::system_service_server::{SystemService, SystemServiceServer};
