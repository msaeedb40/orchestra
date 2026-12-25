//! Kubernetes API client helpers executed against a cluster control-plane node.

use orchestra_core::error::KubernetesError;
use orchestra_core::traits::RuntimeProvider;

const DEFAULT_KUBECONFIG: &str = "/etc/kubernetes/admin.conf";

/// Lightweight Kubernetes API client that delegates `kubectl` calls to a
/// cluster control-plane node via `RuntimeProvider`.
#[derive(Debug, Clone)]
pub struct KubeClient {
    control_plane_container_id: String,
    kubeconfig_path: String,
}

impl KubeClient {
    /// Creates a new `KubeClient` targeting the given control-plane container.
    pub fn new(control_plane_container_id: impl Into<String>) -> Self {
        Self {
            control_plane_container_id: control_plane_container_id.into(),
            kubeconfig_path: DEFAULT_KUBECONFIG.to_string(),
        }
    }

    /// Overrides the kubeconfig path inside the control-plane container.
    pub fn with_kubeconfig(mut self, path: impl Into<String>) -> Self {
        self.kubeconfig_path = path.into();
        self
    }

    /// Runs `kubectl` with the given arguments inside the control-plane node.
    pub async fn kubectl<R: RuntimeProvider>(
        &self,
        runtime: &R,
        args: &[&str],
    ) -> Result<String, KubernetesError> {
        let mut cmd = Vec::with_capacity(args.len() + 3);
        cmd.push("kubectl");
        cmd.push("--kubeconfig");
        cmd.push(&self.kubeconfig_path);
        cmd.extend_from_slice(args);

        let (code, output) = runtime
            .exec_in_node(&self.control_plane_container_id, &cmd)
            .await
            .map_err(|e| KubernetesError::ApiUnavailable(format!("kubectl exec failed: {e}")))?;

        if code != 0 {
            return Err(KubernetesError::ApiUnavailable(format!(
                "kubectl {:?} exited with {code}: {}",
                args,
                output.trim()
            )));
        }

        Ok(output)
    }

    /// Checks whether the API server reports ready via `/readyz`.
    pub async fn is_ready<R: RuntimeProvider>(&self, runtime: &R) -> bool {
        self.kubectl(runtime, &["get", "--raw=/readyz"])
            .await
            .map(|out| out.trim() == "ok")
            .unwrap_or(false)
    }

    /// Returns parsed JSON for `kubectl get <resource> -o json`.
    pub async fn get_json<R: RuntimeProvider>(
        &self,
        runtime: &R,
        args: &[&str],
    ) -> Result<serde_json::Value, KubernetesError> {
        let mut full_args = Vec::with_capacity(args.len() + 3);
        full_args.push("get");
        full_args.extend_from_slice(args);
        full_args.push("-o");
        full_args.push("json");

        let raw = self.kubectl(runtime, &full_args).await?;
        serde_json::from_str(&raw).map_err(|e| {
            KubernetesError::ApiUnavailable(format!("Failed to parse kubectl JSON output: {e}"))
        })
    }
}
