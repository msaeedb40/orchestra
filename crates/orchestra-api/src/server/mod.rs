//! gRPC server transport and listener helpers.

use crate::grpc::{
    ClusterService, ClusterServiceServer, EbpfService, EbpfServiceServer, MeshService,
    MeshServiceServer, NetworkService, NetworkServiceServer, NodeService, NodeServiceServer,
    SystemService, SystemServiceServer,
};
use std::future::Future;
use std::net::SocketAddr;
use tonic::transport::{Error, Server};

/// Serves all Orchestra gRPC services on `addr` until `shutdown` completes.
pub async fn serve_with_shutdown<S, F>(
    addr: SocketAddr,
    service: S,
    shutdown: F,
) -> Result<(), Error>
where
    S: SystemService
        + ClusterService
        + NodeService
        + NetworkService
        + EbpfService
        + MeshService
        + Clone
        + Send
        + Sync
        + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    Server::builder()
        .add_service(SystemServiceServer::new(service.clone()))
        .add_service(ClusterServiceServer::new(service.clone()))
        .add_service(NodeServiceServer::new(service.clone()))
        .add_service(NetworkServiceServer::new(service.clone()))
        .add_service(EbpfServiceServer::new(service.clone()))
        .add_service(MeshServiceServer::new(service))
        .serve_with_shutdown(addr, shutdown)
        .await
}
