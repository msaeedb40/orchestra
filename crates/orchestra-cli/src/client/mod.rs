//! CLI gRPC client connection helper.

pub use orchestra_api::OrchestraClient;

/// Connects to an `orchestrad` gRPC endpoint URL.
pub async fn connect(daemon_url: &str) -> Result<OrchestraClient, tonic::transport::Error> {
    OrchestraClient::connect(daemon_url.to_string()).await
}
