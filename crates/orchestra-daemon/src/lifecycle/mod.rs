//! Daemon and cluster lifecycle coordinator (start, stop, node reload).

use orchestra_core::node::{Node, NodeState};
use orchestra_core::traits::RuntimeProvider;
use orchestra_storage::database::Database;
use orchestra_storage::repository::node::save_node;
use tonic::Status;

const KUBELET_RELOAD_CMD: &str = "systemctl daemon-reload && systemctl restart kubelet";

/// Starts all nodes of a cluster concurrently, reloads systemd, restarts
/// kubelet in each started node, and persists them as `Ready`.
pub async fn start_cluster_nodes<R: RuntimeProvider + Clone + 'static>(
    db: &Database,
    runtime: R,
    nodes: Vec<Node>,
) -> Result<(), Status> {
    let mut join_set = tokio::task::JoinSet::new();
    for node in nodes {
        let rt = runtime.clone();
        join_set.spawn(async move {
            if let Some(ref cid) = node.status.container_id {
                rt.start_node(cid).await.map_err(|e| {
                    Status::internal(format!("Failed to start node {}: {e}", node.name))
                })?;
                match rt
                    .exec_in_node(cid, &["sh", "-c", KUBELET_RELOAD_CMD])
                    .await
                {
                    Ok((0, _)) => {}
                    Ok((code, out)) => {
                        tracing::warn!(
                            node = %node.name,
                            exit_code = code,
                            output = %out.trim(),
                            "Failed to reload systemd and restart kubelet"
                        );
                    }
                    Err(e) => {
                        tracing::warn!(
                            node = %node.name,
                            error = %e,
                            "Failed to execute kubelet restart command"
                        );
                    }
                }
            }
            Ok::<Node, Status>(node)
        });
    }

    while let Some(res) = join_set.join_next().await {
        let mut node = res.map_err(|e| Status::internal(e.to_string()))??;
        if node.status.container_id.is_some() {
            node.status.state = NodeState::Ready;
            save_node(db, &node)
                .await
                .map_err(|e| Status::internal(e.to_string()))?;
        }
    }

    Ok(())
}

/// Stops all nodes of a cluster concurrently and persists them as `Stopped`.
pub async fn stop_cluster_nodes<R: RuntimeProvider + Clone + 'static>(
    db: &Database,
    runtime: R,
    nodes: Vec<Node>,
    timeout_secs: u32,
) -> Result<(), Status> {
    let mut join_set = tokio::task::JoinSet::new();
    for node in nodes {
        let rt = runtime.clone();
        join_set.spawn(async move {
            if let Some(ref cid) = node.status.container_id {
                rt.stop_node(cid, timeout_secs).await.map_err(|e| {
                    Status::internal(format!("Failed to stop node {}: {e}", node.name))
                })?;
            }
            Ok::<Node, Status>(node)
        });
    }

    while let Some(res) = join_set.join_next().await {
        let mut node = res.map_err(|e| Status::internal(e.to_string()))??;
        if node.status.container_id.is_some() {
            node.status.state = NodeState::Stopped;
            save_node(db, &node)
                .await
                .map_err(|e| Status::internal(e.to_string()))?;
        }
    }

    Ok(())
}
