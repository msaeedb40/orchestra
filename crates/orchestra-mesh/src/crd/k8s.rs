//! In-cluster Kubernetes API client for reading `Mesh` CRs and patching `meshes/status`.
//!
//! Uses a trait boundary (`MeshCrdClient`) so reconciliation and status reporting can be
//! tested without a live API server. The default in-cluster implementation invokes `curl`
//! with the pod ServiceAccount bearer token and cluster CA certificate, avoiding heavy TLS
//! crate dependencies in `orchestra-mesh`.

use super::{
    InClusterConfig, MeshResource, MeshStatus, mesh_list_path, mesh_resource_path,
    mesh_status_path,
    meshvip::{
        MeshVipResource, MeshVipStatus, meshvip_list_path, meshvip_status_path, reconcile_mesh_vip,
    },
    reconcile_mesh_resource,
};
use crate::control_plane::MeshControlPlane;
use crate::error::MeshError;
use serde::{Deserialize, Serialize};
use std::process::Command;

/// Kubernetes list envelope for `meshes.mesh.orchestra.io/v1alpha1`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MeshList {
    #[serde(default)]
    pub items: Vec<MeshResource>,
}

/// Kubernetes list envelope for `meshvips.mesh.orchestra.io/v1alpha1`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MeshVipList {
    #[serde(default)]
    pub items: Vec<MeshVipResource>,
}

/// Abstract Kubernetes API client for `Mesh` CRs.
pub trait MeshCrdClient {
    fn list_meshes(&self, namespace: &str) -> Result<Vec<MeshResource>, MeshError>;
    fn get_mesh(&self, namespace: &str, name: &str) -> Result<MeshResource, MeshError>;
    fn patch_status(
        &self,
        namespace: &str,
        name: &str,
        status: &MeshStatus,
    ) -> Result<(), MeshError>;
}

/// Reads `Mesh` CRs and patches `meshes/status` using the pod ServiceAccount credentials.
#[derive(Debug, Clone)]
pub struct InClusterCurlClient {
    config: InClusterConfig,
}

impl InClusterCurlClient {
    pub fn new(config: InClusterConfig) -> Self {
        Self { config }
    }

    fn read_token(&self) -> Result<String, MeshError> {
        std::fs::read_to_string(&self.config.token_path)
            .map(|s| s.trim().to_string())
            .map_err(|e| {
                MeshError::InvalidConfig(format!(
                    "failed to read ServiceAccount token '{}': {e}",
                    self.config.token_path.display()
                ))
            })
    }

    fn request(&self, method: &str, path: &str, body: Option<&str>) -> Result<String, MeshError> {
        let token = self.read_token()?;
        let url = format!("{}{}", self.config.api_server.trim_end_matches('/'), path);

        let mut cmd = Command::new("curl");
        cmd.arg("--silent")
            .arg("--show-error")
            .arg("--fail-with-body")
            .arg("--max-time")
            .arg("10")
            .arg("--cacert")
            .arg(&self.config.ca_cert_path)
            .arg("-X")
            .arg(method)
            .arg("-H")
            .arg(format!("Authorization: Bearer {token}"))
            .arg("-H")
            .arg("Accept: application/json");

        if let Some(payload) = body {
            cmd.arg("-H")
                .arg("Content-Type: application/merge-patch+json")
                .arg("--data-binary")
                .arg(payload);
        }

        cmd.arg(&url);

        let output = cmd.output().map_err(|e| {
            MeshError::ProviderError(format!("failed to invoke curl for {url}: {e}"))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            return Err(MeshError::ProviderError(format!(
                "Kubernetes API {method} {path} failed ({}): {stderr} {stdout}",
                output.status
            )));
        }

        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

impl MeshCrdClient for InClusterCurlClient {
    fn list_meshes(&self, namespace: &str) -> Result<Vec<MeshResource>, MeshError> {
        let body = self.request("GET", &mesh_list_path(namespace), None)?;
        let list: MeshList = serde_json::from_str(&body)
            .map_err(|e| MeshError::InvalidConfig(format!("failed to parse MeshList: {e}")))?;
        Ok(list.items)
    }

    fn get_mesh(&self, namespace: &str, name: &str) -> Result<MeshResource, MeshError> {
        let body = self.request("GET", &mesh_resource_path(namespace, name), None)?;
        let mesh: MeshResource = serde_json::from_str(&body)
            .map_err(|e| MeshError::InvalidConfig(format!("failed to parse Mesh CR: {e}")))?;
        Ok(mesh)
    }

    fn patch_status(
        &self,
        namespace: &str,
        name: &str,
        status: &MeshStatus,
    ) -> Result<(), MeshError> {
        let payload = serde_json::json!({ "status": status }).to_string();
        let _ = self.request("PATCH", &mesh_status_path(namespace, name), Some(&payload))?;
        Ok(())
    }
}

impl InClusterCurlClient {
    /// Lists `MeshVIP` CRs in `namespace`.
    pub fn list_meshvips(&self, namespace: &str) -> Result<Vec<MeshVipResource>, MeshError> {
        let body = self.request("GET", &meshvip_list_path(namespace), None)?;
        let list: MeshVipList = serde_json::from_str(&body)
            .map_err(|e| MeshError::InvalidConfig(format!("failed to parse MeshVipList: {e}")))?;
        Ok(list.items)
    }

    /// Patches the `meshvips/status` subresource for `namespace/name`.
    pub fn patch_meshvip_status(
        &self,
        namespace: &str,
        name: &str,
        status: &MeshVipStatus,
    ) -> Result<(), MeshError> {
        let payload = serde_json::json!({ "status": status }).to_string();
        let _ = self.request(
            "PATCH",
            &meshvip_status_path(namespace, name),
            Some(&payload),
        )?;
        Ok(())
    }

    /// Ensures a Kubernetes `Service` exists for an allocated `MeshVIP` entry,
    /// exposing the allocated VIP via `spec.externalIPs`.
    pub fn ensure_meshvip_service(
        &self,
        namespace: &str,
        name: &str,
        cluster: &str,
        vip_address: &str,
        ports: &[super::meshvip::MeshVipPortSpec],
    ) -> Result<(), MeshError> {
        let svc_ports: Vec<serde_json::Value> = if ports.is_empty() {
            vec![serde_json::json!({
                "name": "api",
                "port": 6443,
                "targetPort": 6443,
                "protocol": "TCP"
            })]
        } else {
            ports
                .iter()
                .map(|p| {
                    let mut obj = serde_json::json!({
                        "port": p.port,
                        "targetPort": p.target_port.unwrap_or(p.port),
                        "protocol": p.protocol
                    });
                    if let Some(ref port_name) = p.name {
                        obj["name"] = serde_json::json!(port_name);
                    }
                    obj
                })
                .collect()
        };

        let payload = serde_json::json!({
            "apiVersion": "v1",
            "kind": "Service",
            "metadata": {
                "name": name,
                "namespace": namespace,
                "labels": {
                    "app.kubernetes.io/managed-by": "orchestra-mesh-agent",
                    "mesh.orchestra.io/cluster": cluster
                },
                "annotations": {
                    "mesh.orchestra.io/vip": vip_address
                }
            },
            "spec": {
                "type": "ClusterIP",
                "externalIPs": [vip_address],
                "ports": svc_ports
            }
        })
        .to_string();

        let item_path = format!("/api/v1/namespaces/{namespace}/services/{name}");
        match self.request("GET", &item_path, None) {
            Ok(_) => {
                let _ = self.request("PATCH", &item_path, Some(&payload))?;
            }
            Err(_) => {
                let list_path = format!("/api/v1/namespaces/{namespace}/services");
                let mut cmd = Command::new("curl");
                let token = self.read_token()?;
                let url = format!(
                    "{}{}",
                    self.config.api_server.trim_end_matches('/'),
                    list_path
                );
                let output = cmd
                    .arg("--silent")
                    .arg("--show-error")
                    .arg("--fail-with-body")
                    .arg("--max-time")
                    .arg("10")
                    .arg("--cacert")
                    .arg(&self.config.ca_cert_path)
                    .arg("-X")
                    .arg("POST")
                    .arg("-H")
                    .arg(format!("Authorization: Bearer {token}"))
                    .arg("-H")
                    .arg("Accept: application/json")
                    .arg("-H")
                    .arg("Content-Type: application/json")
                    .arg("--data-binary")
                    .arg(&payload)
                    .arg(&url)
                    .output()
                    .map_err(|e| {
                        MeshError::ProviderError(format!("failed to invoke curl for {url}: {e}"))
                    })?;
                if !output.status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    return Err(MeshError::ProviderError(format!(
                        "Kubernetes API POST {list_path} failed ({}): {stderr} {stdout}",
                        output.status
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Lists all `MeshVIP` CRs in `namespace`, reconciles each into `cp`, ensures
/// corresponding Kubernetes `Service`s exist, and patches `meshvips/status`.
pub fn reconcile_meshvips_from_client(
    client: &InClusterCurlClient,
    cp: &mut MeshControlPlane,
    namespace: &str,
) -> Result<Vec<(String, MeshVipStatus)>, MeshError> {
    let items = client.list_meshvips(namespace)?;
    let mut results = Vec::with_capacity(items.len());
    for resource in items {
        let name = resource.metadata.name.clone();
        let ns = resource
            .metadata
            .namespace
            .clone()
            .unwrap_or_else(|| namespace.to_string());
        let status = reconcile_mesh_vip(cp, &resource)?;
        for alloc in &status.allocated_addresses {
            let ports = resource
                .spec
                .services
                .iter()
                .find(|s| s.name == alloc.service && s.namespace == alloc.namespace)
                .map(|s| s.ports.as_slice())
                .unwrap_or(&[]);
            if let Err(e) = client.ensure_meshvip_service(
                &alloc.namespace,
                &alloc.service,
                &alloc.cluster,
                &alloc.address,
                ports,
            ) {
                eprintln!(
                    "[orchestra-mesh] failed to reconcile Service {}/{}: {e}",
                    alloc.namespace, alloc.service
                );
                tracing::warn!(
                    service = %alloc.service,
                    namespace = %alloc.namespace,
                    error = %e,
                    "Failed to reconcile MeshVIP Kubernetes Service"
                );
            }
        }
        client.patch_meshvip_status(&ns, &name, &status)?;
        results.push((name, status));
    }
    Ok(results)
}

/// Fetches the desired `Mesh` CR from `client`, reconciles it into `cp`, and patches `meshes/status`.
///
/// If `mesh_name` is `None`, lists `Mesh` CRs in `namespace` and reconciles the first one found.
/// Returns `Ok(None)` when no `Mesh` CR exists in `namespace`.
pub fn reconcile_from_client(
    client: &dyn MeshCrdClient,
    cp: &mut MeshControlPlane,
    namespace: &str,
    mesh_name: Option<&str>,
) -> Result<Option<(String, MeshStatus)>, MeshError> {
    let resource = match mesh_name {
        Some(name) => client.get_mesh(namespace, name)?,
        None => {
            let mut items = client.list_meshes(namespace)?;
            if items.is_empty() {
                return Ok(None);
            }
            items.remove(0)
        }
    };

    let name = resource.metadata.name.clone();
    let ns = resource
        .metadata
        .namespace
        .clone()
        .unwrap_or_else(|| namespace.to_string());
    let status = reconcile_mesh_resource(cp, &resource)?;
    client.patch_status(&ns, &name, &status)?;
    Ok(Some((name, status)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct MockMeshClient {
        meshes: Vec<MeshResource>,
        patched: RefCell<Vec<(String, String, MeshStatus)>>,
    }

    impl MeshCrdClient for MockMeshClient {
        fn list_meshes(&self, _namespace: &str) -> Result<Vec<MeshResource>, MeshError> {
            Ok(self.meshes.clone())
        }

        fn get_mesh(&self, _namespace: &str, name: &str) -> Result<MeshResource, MeshError> {
            self.meshes
                .iter()
                .find(|m| m.metadata.name == name)
                .cloned()
                .ok_or_else(|| MeshError::ClusterNotFound(name.to_string()))
        }

        fn patch_status(
            &self,
            namespace: &str,
            name: &str,
            status: &MeshStatus,
        ) -> Result<(), MeshError> {
            self.patched.borrow_mut().push((
                namespace.to_string(),
                name.to_string(),
                status.clone(),
            ));
            Ok(())
        }
    }

    #[test]
    fn test_reconcile_from_client_patches_status() {
        let mesh: MeshResource = serde_json::from_str(
            r#"{
                "apiVersion": "mesh.orchestra.io/v1alpha1",
                "kind": "Mesh",
                "metadata": { "name": "orchestra-mesh", "namespace": "orchestra-system" },
                "spec": {
                    "enabled": true,
                    "clusters": [
                        {
                            "name": "mycluster0",
                            "cni": "cilium",
                            "endpoint": { "address": "172.24.0.2", "port": 51820 },
                            "networking": {
                                "podCIDR": ["10.10.0.0/16"],
                                "serviceCIDR": "10.116.0.0/12"
                            }
                        },
                        {
                            "name": "mycluster6",
                            "cni": "calico",
                            "endpoint": { "address": "172.16.0.2", "port": 51820 },
                            "networking": {
                                "podCIDR": ["10.40.0.0/16"],
                                "serviceCIDR": "10.98.0.0/12"
                            }
                        }
                    ]
                }
            }"#,
        )
        .unwrap();

        let client = MockMeshClient {
            meshes: vec![mesh],
            patched: RefCell::new(Vec::new()),
        };
        let mut cp = MeshControlPlane::new();

        let result = reconcile_from_client(&client, &mut cp, "orchestra-system", None)
            .unwrap()
            .expect("expected reconciled Mesh");
        assert_eq!(result.0, "orchestra-mesh");
        assert_eq!(result.1.connected_clusters, 2);
        assert_eq!(result.1.active_tunnels, 1);

        let patched = client.patched.borrow();
        assert_eq!(patched.len(), 1);
        assert_eq!(patched[0].0, "orchestra-system");
        assert_eq!(patched[0].1, "orchestra-mesh");
        assert_eq!(patched[0].2.conditions[0].status, "True");
    }

    #[test]
    fn test_reconcile_from_client_returns_none_when_empty() {
        let client = MockMeshClient {
            meshes: Vec::new(),
            patched: RefCell::new(Vec::new()),
        };
        let mut cp = MeshControlPlane::new();
        let result = reconcile_from_client(&client, &mut cp, "orchestra-system", None).unwrap();
        assert!(result.is_none());
        assert!(client.patched.borrow().is_empty());
    }
}
