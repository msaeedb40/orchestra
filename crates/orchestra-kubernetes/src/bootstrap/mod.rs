//! Kubernetes cluster bootstrap coordinator.

use crate::kubeadm::generate_init_config;
use crate::kubeconfig::rewrite_server_endpoint;
use orchestra_core::cluster::ClusterSpec;
use orchestra_core::error::KubernetesError;
use orchestra_core::traits::RuntimeProvider;
use tracing::info;

/// Coordinates the bootstrapping of a Kubernetes cluster via kubeadm.
pub struct ClusterBootstrapper<R: RuntimeProvider> {
    runtime: R,
}

impl<R: RuntimeProvider> ClusterBootstrapper<R> {
    pub fn new(runtime: R) -> Self {
        Self { runtime }
    }

    /// Bootstraps the primary control-plane node.
    pub async fn init_control_plane(
        &self,
        container_id: &str,
        spec: &ClusterSpec,
        node_ip: &str,
        host_port: u16,
    ) -> Result<String, KubernetesError> {
        info!(container_id, "Generating kubeadm configuration");
        let init_config = generate_init_config(spec, node_ip)?;

        // 1. Write kubeadm config inside container
        let write_cmd = format!("cat <<'EOF' > /tmp/kubeadm-config.yaml\n{init_config}\nEOF");
        let (exit_code, output) = self
            .runtime
            .exec_in_node(container_id, &["sh", "-c", &write_cmd])
            .await
            .map_err(|e| KubernetesError::KubeadmInitFailed(e.to_string()))?;

        if exit_code != 0 {
            return Err(KubernetesError::KubeadmInitFailed(format!(
                "Failed to write kubeadm config: {output}"
            )));
        }

        // 2. Execute kubeadm init (skip kube-proxy addon when Orchestra or CNI handles service proxy)
        info!(container_id, "Executing kubeadm init");
        let skip_proxy_flag = if matches!(
            spec.service_proxy_mode,
            orchestra_core::network::ServiceProxyMode::KubeProxy
        ) {
            ""
        } else {
            " --skip-phases=addon/kube-proxy"
        };
        let init_cmd = format!(
            "kubeadm init --config=/tmp/kubeadm-config.yaml --ignore-preflight-errors=all{skip_proxy_flag} --v=5"
        );
        let (exit_code, output) = self
            .runtime
            .exec_in_node(container_id, &["sh", "-c", &init_cmd])
            .await
            .map_err(|e| KubernetesError::KubeadmInitFailed(e.to_string()))?;

        if exit_code != 0 {
            return Err(KubernetesError::KubeadmInitFailed(format!(
                "kubeadm init failed with code {exit_code}: {output}"
            )));
        }

        // 3. Setup RBAC permissions and extract admin kubeconfig
        let _ = self
            .runtime
            .exec_in_node(
                container_id,
                &[
                    "sh",
                    "-c",
                    "kubectl --kubeconfig=/etc/kubernetes/super-admin.conf create clusterrolebinding kubernetes-admin-binding --clusterrole=cluster-admin --user=kubernetes-admin 2>/dev/null || true; \
                     kubectl --kubeconfig=/etc/kubernetes/super-admin.conf create rolebinding -n kube-public cluster-info --clusterrole=system:discovery --group=system:authenticated --group=system:unauthenticated 2>/dev/null || true",
                ],
            )
            .await;

        let (exit_code, raw_kubeconfig) = self
            .runtime
            .exec_in_node(
                container_id,
                &[
                    "sh",
                    "-c",
                    "if [ -f /etc/kubernetes/super-admin.conf ]; then cat /etc/kubernetes/super-admin.conf; else cat /etc/kubernetes/admin.conf; fi",
                ],
            )
            .await
            .map_err(|e| KubernetesError::KubeconfigError(e.to_string()))?;

        if exit_code != 0 {
            return Err(KubernetesError::KubeconfigError(format!(
                "Failed to read admin.conf: {raw_kubeconfig}"
            )));
        }

        // 4. Rewrite server endpoint for host access
        let host_kubeconfig = rewrite_server_endpoint(&raw_kubeconfig, host_port)?;
        info!(container_id, "Control plane initialized successfully");

        Ok(host_kubeconfig)
    }

    /// Joins a worker node to the cluster.
    pub async fn join_worker(
        &self,
        worker_container_id: &str,
        join_command: &str,
    ) -> Result<(), KubernetesError> {
        info!(worker_container_id, "Executing kubeadm join on worker node");
        let full_cmd = format!("{join_command} --ignore-preflight-errors=all");

        let (exit_code, output) = self
            .runtime
            .exec_in_node(worker_container_id, &["sh", "-c", &full_cmd])
            .await
            .map_err(|e| KubernetesError::KubeadmJoinFailed {
                node_id: worker_container_id.to_string(),
                message: e.to_string(),
            })?;

        if exit_code != 0 {
            return Err(KubernetesError::KubeadmJoinFailed {
                node_id: worker_container_id.to_string(),
                message: output,
            });
        }

        info!(worker_container_id, "Worker joined cluster successfully");
        Ok(())
    }

    /// Applies a Kubernetes YAML manifest inside the control-plane node.
    pub async fn apply_manifest(
        &self,
        cp_container_id: &str,
        manifest_yaml: &str,
    ) -> Result<(), KubernetesError> {
        let cmd = format!(
            "cat <<'EOF' | kubectl --kubeconfig=/etc/kubernetes/admin.conf apply -f -\n{manifest_yaml}\nEOF"
        );
        let (exit_code, output) = self
            .runtime
            .exec_in_node(cp_container_id, &["sh", "-c", &cmd])
            .await
            .map_err(|e| KubernetesError::ManifestApplyFailed(e.to_string()))?;

        if exit_code != 0 {
            return Err(KubernetesError::ManifestApplyFailed(format!(
                "kubectl apply failed with code {exit_code}: {output}"
            )));
        }

        info!(cp_container_id, "Applied Kubernetes manifest successfully");
        Ok(())
    }

    /// Installs Cilium with kubeProxyReplacement=true when CNI proxy mode is selected.
    pub async fn install_cilium(
        &self,
        cp_container_id: &str,
        spec: &ClusterSpec,
        cp_ip: &str,
    ) -> Result<(), KubernetesError> {
        info!(cp_container_id, pod_cidr = %spec.pod_cidr, "Installing Cilium with kubeProxyReplacement=true");
        let cmd = format!(
            "if command -v helm >/dev/null 2>&1; then \
                helm repo add cilium https://helm.cilium.io/ >/dev/null 2>&1 || true; \
                helm upgrade --install cilium cilium/cilium --namespace kube-system \
                    --kubeconfig /etc/kubernetes/admin.conf \
                    --set kubeProxyReplacement=true \
                    --set k8sServiceHost={cp_ip} \
                    --set k8sServicePort=6443 \
                    --set ipam.operator.clusterPoolIPv4PodCIDRList={pod_cidr}; \
             else \
                echo 'helm not installed on node; skipping automatic Cilium install' >&2; \
             fi",
            pod_cidr = spec.pod_cidr
        );
        let (exit_code, output) = self
            .runtime
            .exec_in_node(cp_container_id, &["sh", "-c", &cmd])
            .await
            .map_err(|e| KubernetesError::ManifestApplyFailed(e.to_string()))?;

        if exit_code != 0 {
            return Err(KubernetesError::ManifestApplyFailed(format!(
                "Cilium install failed with code {exit_code}: {output}"
            )));
        }
        Ok(())
    }
}
