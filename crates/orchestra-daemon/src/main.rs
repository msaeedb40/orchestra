//! Daemon binary entry point (`orchestrad`).

use clap::Parser;
use orchestra_api::cluster::cluster_service_server::ClusterServiceServer;
use orchestra_api::ebpf::ebpf_service_server::EbpfServiceServer;
use orchestra_api::mesh::mesh_service_server::MeshServiceServer;
use orchestra_api::network::network_service_server::NetworkServiceServer;
use orchestra_api::node::node_service_server::NodeServiceServer;
use orchestra_api::system::system_service_server::SystemServiceServer;
use orchestra_core::traits::RuntimeProviderKind;
use orchestra_daemon::reconciliation::run_reconciler;
use orchestra_daemon::signals::shutdown_signal;
use orchestra_daemon::{DaemonState, GrpcServer};
use orchestra_runtime::{DockerClient, DockerRuntimeProvider, OrchestraRuntime};
use orchestra_storage::Database;
use std::net::SocketAddr;
use std::path::PathBuf;
use tonic::transport::Server;
use tracing::{Level, info, warn};

#[derive(Parser, Debug)]
#[command(name = "orchestrad", author, version, about = "Orchestra Daemon")]
struct Args {
    /// Address to bind the gRPC API server
    #[arg(short, long, default_value = "127.0.0.1:50051")]
    listen_addr: SocketAddr,

    /// Database file path (defaults to in-memory if empty)
    #[arg(short, long)]
    db_path: Option<PathBuf>,

    /// Container runtime provider: containerd (default) or docker (optional)
    #[arg(
        long = "runtime",
        env = "ORCHESTRA_RUNTIME_PROVIDER",
        default_value = "containerd"
    )]
    runtime_provider: RuntimeProviderKind,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_max_level(Level::INFO).init();

    let args = Args::parse();
    info!("Starting orchestrad v{}", env!("CARGO_PKG_VERSION"));

    let containerd_socket = std::env::var("CONTAINERD_SOCKET")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/run/containerd/containerd.sock".to_string());
    if std::path::Path::new(&containerd_socket).exists() {
        info!(socket = %containerd_socket, "Detected containerd socket");
    } else {
        warn!(socket = %containerd_socket, "containerd socket not found; CRI operations require containerd");
    }

    let db = match args.db_path {
        Some(path) => Database::open(path)?,
        None => Database::open_in_memory()?,
    };
    orchestra_storage::run_migrations(&db).await?;

    let runtime = match args.runtime_provider {
        RuntimeProviderKind::Containerd => {
            info!(
                provider = "containerd",
                socket = %containerd_socket,
                "Using containerd runtime provider (default)"
            );
            OrchestraRuntime::default_containerd()
        }
        RuntimeProviderKind::Docker => {
            let client = match DockerClient::connect() {
                Ok(c) => {
                    info!(provider = "docker", "Using Docker Engine runtime provider");
                    c
                }
                Err(e) => {
                    warn!(
                        error = %e,
                        "Docker socket unavailable; using lazy Docker client"
                    );
                    DockerClient::connect_lazy()?
                }
            };
            OrchestraRuntime::Docker(DockerRuntimeProvider::new(client))
        }
    };
    let state = DaemonState::new(db, runtime);
    let grpc = GrpcServer::new(state.clone());

    // Spawn the reconciliation loop in the background before accepting gRPC
    tokio::spawn(run_reconciler(state));

    info!(addr = %args.listen_addr, "Binding gRPC API server");

    Server::builder()
        .add_service(SystemServiceServer::new(grpc.clone()))
        .add_service(ClusterServiceServer::new(grpc.clone()))
        .add_service(NodeServiceServer::new(grpc.clone()))
        .add_service(NetworkServiceServer::new(grpc.clone()))
        .add_service(EbpfServiceServer::new(grpc.clone()))
        .add_service(MeshServiceServer::new(grpc))
        .serve_with_shutdown(args.listen_addr, shutdown_signal())
        .await?;

    Ok(())
}
