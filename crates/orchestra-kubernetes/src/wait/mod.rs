//! Node readiness and API polling wait helpers.

use crate::client::KubeClient;
use orchestra_core::error::KubernetesError;
use orchestra_core::traits::RuntimeProvider;
use std::time::Duration;
use tokio::time::{Instant, sleep};

/// Polls `/readyz` via `client` until the API server responds `ok` or `timeout` elapses.
pub async fn wait_for_api_ready<R: RuntimeProvider>(
    client: &KubeClient,
    runtime: &R,
    timeout: Duration,
    poll_interval: Duration,
) -> Result<(), KubernetesError> {
    let deadline = Instant::now() + timeout;
    loop {
        if client.is_ready(runtime).await {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(KubernetesError::ApiUnavailable(format!(
                "API server did not become ready within {:?}",
                timeout
            )));
        }
        sleep(poll_interval).await;
    }
}

/// Polls a node's `Ready` condition until it is `True` or `timeout` elapses.
pub async fn wait_for_node_ready<R: RuntimeProvider>(
    client: &KubeClient,
    runtime: &R,
    node_name: &str,
    timeout: Duration,
    poll_interval: Duration,
) -> Result<(), KubernetesError> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(json) = client.get_json(runtime, &["node", node_name]).await {
            let ready = json
                .pointer("/status/conditions")
                .and_then(|v| v.as_array())
                .map(|conds| {
                    conds.iter().any(|c| {
                        c.get("type").and_then(|t| t.as_str()) == Some("Ready")
                            && c.get("status").and_then(|s| s.as_str()) == Some("True")
                    })
                })
                .unwrap_or(false);
            if ready {
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            return Err(KubernetesError::NodeNotReady {
                node_id: node_name.to_string(),
            });
        }
        sleep(poll_interval).await;
    }
}
