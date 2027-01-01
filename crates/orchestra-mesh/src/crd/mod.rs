//! Kubernetes `Mesh` CRD (`mesh.orchestra.io/v1alpha1`) types, validation,
//! and desired-state reconciliation into [`MeshControlPlane`].

pub mod k8s;
pub mod meshvip;

pub use k8s::{
    InClusterCurlClient, MeshCrdClient, MeshList, MeshVipList, reconcile_from_client,
    reconcile_meshvips_from_client,
};
pub use meshvip::{
    MESH_VIP_API_VERSION, MESH_VIP_CRD_GROUP, MESH_VIP_CRD_PLURAL, MESH_VIP_CRD_VERSION,
    MESH_VIP_KIND, MeshVipAllocation, MeshVipResource, MeshVipSpec, MeshVipStatus,
    reconcile_mesh_vip,
};

use crate::control_plane::MeshControlPlane;
use crate::error::MeshError;
use crate::service_discovery::MeshEndpoint;
use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

pub const MESH_API_VERSION: &str = "mesh.orchestra.io/v1alpha1";
pub const MESH_KIND: &str = "Mesh";
pub const MESH_CRD_GROUP: &str = "mesh.orchestra.io";
pub const MESH_CRD_VERSION: &str = "v1alpha1";
pub const MESH_CRD_PLURAL: &str = "meshes";
pub const MESH_FINALIZER: &str = "mesh.orchestra.io/cleanup";

/// Canonical Kubernetes `Mesh` Custom Resource.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshResource {
    pub api_version: String,
    pub kind: String,
    pub metadata: MeshMetadata,
    pub spec: MeshSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<MeshStatus>,
}

/// Kubernetes object metadata subset used by `Mesh`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshMetadata {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_version: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finalizers: Vec<String>,
}

/// Desired state for an Orchestra Mesh (`Mesh.spec`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshSpec {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disconnect_policy: Option<String>,
    #[serde(default)]
    pub transport: MeshTransportSpec,
    #[serde(default)]
    pub security: MeshSecuritySpec,
    #[serde(default)]
    pub clusters: Vec<MeshClusterSpec>,
    #[serde(default)]
    pub routing: MeshRoutingSpec,
    #[serde(default)]
    pub service_discovery: MeshServiceDiscoverySpec,
    #[serde(default)]
    pub policies: Vec<MeshPolicyRuleSpec>,
    #[serde(default)]
    pub observability: MeshObservabilitySpec,
}

/// Optional cross-cluster access policy rule declared in `Mesh.spec.policies[]`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshPolicyRuleSpec {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_cluster: Option<String>,
    pub source_namespace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_cluster: Option<String>,
    pub target_namespace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_service: Option<String>,
    /// `"Allow"` or `"Deny"` (case-insensitive).
    pub action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshTransportSpec {
    #[serde(rename = "type", default = "default_transport_type")]
    pub transport_type: String,
    #[serde(default = "default_wireguard_port")]
    pub wireguard_port: u16,
    #[serde(default)]
    pub tunnel_interface: String,
}

impl Default for MeshTransportSpec {
    fn default() -> Self {
        Self {
            transport_type: default_transport_type(),
            wireguard_port: default_wireguard_port(),
            tunnel_interface: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshSecuritySpec {
    #[serde(default = "default_trust_domain")]
    pub trust_domain: String,
    #[serde(default = "default_true")]
    pub mutual_tls: bool,
    #[serde(default = "default_true")]
    pub encryption: bool,
}

impl Default for MeshSecuritySpec {
    fn default() -> Self {
        Self {
            trust_domain: default_trust_domain(),
            mutual_tls: true,
            encryption: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshClusterSpec {
    pub name: String,
    pub cni: String,
    pub endpoint: MeshEndpointSpec,
    pub networking: MeshNetworkingSpec,
    #[serde(default)]
    pub services: MeshServicesSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshEndpointSpec {
    pub address: String,
    #[serde(default = "default_wireguard_port")]
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent_keepalive: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshNetworkingSpec {
    #[serde(rename = "podCIDR")]
    pub pod_cidr: Vec<String>,
    #[serde(rename = "serviceCIDR")]
    pub service_cidr: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshServicesSpec {
    #[serde(default)]
    pub export: Vec<MeshServiceRef>,
    #[serde(default)]
    pub import: Vec<MeshServiceRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshServiceRef {
    pub namespace: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshRoutingBgpSpec {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, rename = "localASN", alias = "localAsn")]
    pub local_asn: u32,
    #[serde(default, rename = "peerASN", alias = "peerAsn")]
    pub peer_asn: u32,
    #[serde(default)]
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshRoutingSpec {
    #[serde(default = "default_routing_mode")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topology: Option<String>,
    #[serde(default = "default_true")]
    pub local_preference: bool,
    #[serde(default = "default_true")]
    pub automatic_route_discovery: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bgp: Option<MeshRoutingBgpSpec>,
}

impl Default for MeshRoutingSpec {
    fn default() -> Self {
        Self {
            mode: default_routing_mode(),
            topology: None,
            local_preference: true,
            automatic_route_discovery: true,
            bgp: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshServiceDiscoverySpec {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_trust_domain")]
    pub domain: String,
    #[serde(default = "default_true")]
    pub health_aware: bool,
    #[serde(default = "default_true")]
    pub failover: bool,
}

impl Default for MeshServiceDiscoverySpec {
    fn default() -> Self {
        Self {
            enabled: true,
            domain: default_trust_domain(),
            health_aware: true,
            failover: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshObservabilitySpec {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub metrics: bool,
    #[serde(default = "default_true")]
    pub tracing: bool,
}

impl Default for MeshObservabilitySpec {
    fn default() -> Self {
        Self {
            enabled: true,
            metrics: true,
            tracing: true,
        }
    }
}

/// Observed status reported to `meshes/status`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshStatus {
    pub connected_clusters: usize,
    pub active_tunnels: usize,
    pub established_bgp_sessions: usize,
    #[serde(default)]
    pub conditions: Vec<MeshCondition>,
}

/// Kubernetes-style status condition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshCondition {
    #[serde(rename = "type")]
    pub condition_type: String,
    pub status: String,
    pub reason: String,
    pub message: String,
}

fn default_transport_type() -> String {
    "WireGuard".to_string()
}

fn default_wireguard_port() -> u16 {
    51820
}

fn default_trust_domain() -> String {
    "mesh.local".to_string()
}

fn default_routing_mode() -> String {
    "FullMesh".to_string()
}

fn default_true() -> bool {
    true
}

/// Parses a CRD CNI string (`"cilium"` or `"calico"`, case-insensitive).
pub fn parse_cni(raw: &str) -> Result<CniPlugin, MeshError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cilium" => Ok(CniPlugin::Cilium),
        "calico" => Ok(CniPlugin::Calico),
        other => Err(MeshError::InvalidConfig(format!(
            "unsupported CNI '{other}': expected 'cilium' or 'calico'"
        ))),
    }
}

impl MeshResource {
    /// Validates API identity, cluster specs, CIDRs, endpoints, and checks for Pod CIDR overlaps.
    pub fn validate(&self) -> Result<(), MeshError> {
        if self.api_version != MESH_API_VERSION {
            return Err(MeshError::InvalidConfig(format!(
                "unsupported apiVersion '{}': expected '{MESH_API_VERSION}'",
                self.api_version
            )));
        }
        if self.kind != MESH_KIND {
            return Err(MeshError::InvalidConfig(format!(
                "unsupported kind '{}': expected '{MESH_KIND}'",
                self.kind
            )));
        }
        if self.metadata.name.trim().is_empty() {
            return Err(MeshError::InvalidConfig(
                "metadata.name must not be empty".to_string(),
            ));
        }

        if let Some(ref bgp) = self.spec.routing.bgp
            && let Some(ref engine) = bgp.engine
            && !engine.trim().eq_ignore_ascii_case("frr")
        {
            return Err(MeshError::InvalidConfig(format!(
                "unsupported routing.bgp.engine '{engine}': only 'frr' is supported"
            )));
        }

        for policy in &self.spec.policies {
            if policy.name.trim().is_empty() {
                return Err(MeshError::InvalidConfig(
                    "policy name must not be empty".to_string(),
                ));
            }
            if !matches!(
                policy.action.trim().to_ascii_lowercase().as_str(),
                "allow" | "deny"
            ) {
                return Err(MeshError::InvalidConfig(format!(
                    "invalid policy action '{}' for policy '{}': expected 'Allow' or 'Deny'",
                    policy.action, policy.name
                )));
            }
        }

        let mut seen_names = HashSet::new();
        let mut seen_pod_cidrs: Vec<(String, Ipv4Net)> = Vec::new();

        for cluster in &self.spec.clusters {
            if cluster.name.trim().is_empty() {
                return Err(MeshError::InvalidConfig(
                    "cluster name must not be empty".to_string(),
                ));
            }
            if !seen_names.insert(cluster.name.as_str()) {
                return Err(MeshError::InvalidConfig(format!(
                    "duplicate cluster name '{}' in Mesh spec",
                    cluster.name
                )));
            }

            let _ = parse_cni(&cluster.cni)?;

            cluster.endpoint.address.parse::<IpAddr>().map_err(|e| {
                MeshError::InvalidConfig(format!(
                    "invalid endpoint address '{}' for cluster '{}': {e}",
                    cluster.endpoint.address, cluster.name
                ))
            })?;

            if cluster.networking.pod_cidr.is_empty() {
                return Err(MeshError::InvalidConfig(format!(
                    "cluster '{}' must specify at least one podCIDR",
                    cluster.name
                )));
            }

            cluster
                .networking
                .service_cidr
                .parse::<Ipv4Net>()
                .map_err(|e| {
                    MeshError::InvalidConfig(format!(
                        "invalid serviceCIDR '{}' for cluster '{}': {e}",
                        cluster.networking.service_cidr, cluster.name
                    ))
                })?;

            for raw_cidr in &cluster.networking.pod_cidr {
                let cidr = raw_cidr.parse::<Ipv4Net>().map_err(|e| {
                    MeshError::InvalidConfig(format!(
                        "invalid podCIDR '{raw_cidr}' for cluster '{}': {e}",
                        cluster.name
                    ))
                })?;

                for (other_name, other_cidr) in &seen_pod_cidrs {
                    if other_name != &cluster.name && cidr_overlaps(&cidr, other_cidr) {
                        return Err(MeshError::PodCidrOverlap {
                            cluster_a: other_name.clone(),
                            cluster_b: cluster.name.clone(),
                            cidr: format!("{cidr} <-> {other_cidr}"),
                        });
                    }
                }
                seen_pod_cidrs.push((cluster.name.clone(), cidr));
            }
        }

        Ok(())
    }

    /// Returns the Kubernetes API path for reading this `Mesh` CR.
    pub fn api_path(&self) -> String {
        let ns = self
            .metadata
            .namespace
            .as_deref()
            .unwrap_or("orchestra-system");
        mesh_resource_path(ns, &self.metadata.name)
    }
}

/// Builds the Kubernetes REST path for listing `Mesh` resources in a namespace.
pub fn mesh_list_path(namespace: &str) -> String {
    format!("/apis/{MESH_CRD_GROUP}/{MESH_CRD_VERSION}/namespaces/{namespace}/{MESH_CRD_PLURAL}")
}

/// Builds the Kubernetes REST path for a namespaced `Mesh` resource.
pub fn mesh_resource_path(namespace: &str, name: &str) -> String {
    format!("{}/{name}", mesh_list_path(namespace))
}

/// Builds the Kubernetes REST path for patching a namespaced `Mesh` status subresource.
pub fn mesh_status_path(namespace: &str, name: &str) -> String {
    format!("{}/status", mesh_resource_path(namespace, name))
}

/// In-cluster Kubernetes API connection coordinates derived from standard Pod env vars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InClusterConfig {
    pub api_server: String,
    pub token_path: PathBuf,
    pub ca_cert_path: PathBuf,
    pub namespace: String,
}

impl InClusterConfig {
    /// Reads `KUBERNETES_SERVICE_HOST` and `KUBERNETES_SERVICE_PORT` from the environment.
    pub fn from_env() -> Option<Self> {
        let host = std::env::var("KUBERNETES_SERVICE_HOST").ok()?;
        let port = std::env::var("KUBERNETES_SERVICE_PORT").ok()?;
        let api_server = if host.contains(':') {
            format!("https://[{host}]:{port}")
        } else {
            format!("https://{host}:{port}")
        };
        let namespace = std::env::var("ORCHESTRA_MESH_NAMESPACE")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "orchestra-system".to_string());
        Some(Self {
            api_server,
            token_path: PathBuf::from("/var/run/secrets/kubernetes.io/serviceaccount/token"),
            ca_cert_path: PathBuf::from("/var/run/secrets/kubernetes.io/serviceaccount/ca.crt"),
            namespace,
        })
    }
}

/// Loads a `MeshResource` JSON file from disk.
pub fn load_mesh_from_json_file(path: &Path) -> Result<MeshResource, MeshError> {
    let raw = std::fs::read_to_string(path).map_err(|e| {
        MeshError::InvalidConfig(format!("failed to read Mesh CR '{}': {e}", path.display()))
    })?;
    let resource: MeshResource = serde_json::from_str(&raw).map_err(|e| {
        MeshError::InvalidConfig(format!("failed to parse Mesh CR '{}': {e}", path.display()))
    })?;
    resource.validate()?;
    Ok(resource)
}

/// Idempotently reconciles a validated [`MeshResource`] into [`MeshControlPlane`]
/// and computes the resulting [`MeshStatus`] for `meshes/status`.
pub fn reconcile_mesh_resource(
    cp: &mut MeshControlPlane,
    resource: &MeshResource,
) -> Result<MeshStatus, MeshError> {
    resource.validate()?;

    if !resource.spec.enabled {
        cp.disable();
        return Ok(MeshStatus {
            connected_clusters: 0,
            active_tunnels: 0,
            established_bgp_sessions: 0,
            conditions: vec![MeshCondition {
                condition_type: "Ready".to_string(),
                status: "False".to_string(),
                reason: "MeshDisabled".to_string(),
                message: "Mesh spec.enabled is false; Orchestra-owned resources withdrawn"
                    .to_string(),
            }],
        });
    }

    cp.enable();
    cp.init()?;

    let desired_names: HashSet<&str> = resource
        .spec
        .clusters
        .iter()
        .map(|c| c.name.as_str())
        .collect();

    // Remove clusters that are no longer declared in spec.clusters[].
    let existing_names: Vec<String> = cp.registry.list().iter().map(|c| c.name.clone()).collect();
    for name in existing_names {
        if !desired_names.contains(name.as_str()) {
            let _ = cp.leave_cluster(&name);
        }
    }

    // Add clusters that are declared in spec.clusters[] but not yet registered.
    for cluster in &resource.spec.clusters {
        if cp.registry.get(&cluster.name).is_none() {
            let cni = parse_cni(&cluster.cni)?;
            let pod_cidr = cluster.networking.pod_cidr[0]
                .parse::<Ipv4Net>()
                .map_err(|e| MeshError::InvalidConfig(format!("invalid podCIDR: {e}")))?;
            let service_cidr = cluster
                .networking
                .service_cidr
                .parse::<Ipv4Net>()
                .map_err(|e| MeshError::InvalidConfig(format!("invalid serviceCIDR: {e}")))?;
            let gateway_ip = cluster
                .endpoint
                .address
                .parse::<IpAddr>()
                .map_err(|e| MeshError::InvalidConfig(format!("invalid endpoint IP: {e}")))?;

            cp.join_cluster(
                cluster.name.clone(),
                cni,
                pod_cidr,
                service_cidr,
                gateway_ip,
                cluster.endpoint.port,
            )?;
        }
    }

    // Reconcile declared service exports first so cross-cluster imports can resolve them.
    if resource.spec.service_discovery.enabled {
        for cluster in &resource.spec.clusters {
            let gateway_ip = cluster
                .endpoint
                .address
                .parse::<IpAddr>()
                .map_err(|e| MeshError::InvalidConfig(format!("invalid endpoint IP: {e}")))?;

            for svc_ref in &cluster.services.export {
                let already_exported = cp
                    .discovery
                    .get(&svc_ref.namespace, &svc_ref.name)
                    .is_some_and(|s| s.exported_by.contains(&cluster.name));
                if !already_exported {
                    let ep = MeshEndpoint {
                        cluster_name: cluster.name.clone(),
                        ip: gateway_ip,
                        port: cluster.endpoint.port,
                        protocol: "TCP".to_string(),
                        healthy: true,
                        weight: 100,
                    };
                    cp.export_service(&cluster.name, &svc_ref.namespace, &svc_ref.name, vec![ep])?;
                }
            }
        }

        for cluster in &resource.spec.clusters {
            for svc_ref in &cluster.services.import {
                if !cp
                    .discovery
                    .is_imported_by(&cluster.name, &svc_ref.namespace, &svc_ref.name)
                {
                    let _ = cp.discovery.import_service(
                        &cluster.name,
                        &svc_ref.namespace,
                        &svc_ref.name,
                    );
                }
            }
        }
    }

    let summary = cp.status();
    let _ = cp.reconcile();

    Ok(MeshStatus {
        connected_clusters: summary.cluster_count,
        active_tunnels: summary.tunnel_count,
        established_bgp_sessions: summary.route_count,
        conditions: vec![MeshCondition {
            condition_type: "Ready".to_string(),
            status: "True".to_string(),
            reason: "Reconciled".to_string(),
            message: format!(
                "Reconciled {} cluster(s), {} tunnel(s), {} route(s)",
                summary.cluster_count, summary.tunnel_count, summary.route_count
            ),
        }],
    })
}

fn cidr_overlaps(a: &Ipv4Net, b: &Ipv4Net) -> bool {
    a.contains(&b.network()) || b.contains(&a.network())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_mesh_json() -> &'static str {
        r#"{
            "apiVersion": "mesh.orchestra.io/v1alpha1",
            "kind": "Mesh",
            "metadata": {
                "name": "orchestra-mesh",
                "namespace": "orchestra-system"
            },
            "spec": {
                "enabled": true,
                "transport": {
                    "type": "WireGuard",
                    "wireguardPort": 51820,
                    "tunnelInterface": "orch-net0"
                },
                "security": {
                    "trustDomain": "mesh.local",
                    "mutualTLS": true,
                    "encryption": true
                },
                "clusters": [
                    {
                        "name": "mycluster0",
                        "cni": "cilium",
                        "endpoint": { "address": "172.24.0.2", "port": 51820 },
                        "networking": {
                            "podCIDR": ["10.10.0.0/16"],
                            "serviceCIDR": "10.116.0.0/12"
                        },
                        "services": {
                            "export": [{ "namespace": "orchestra-system", "name": "mycluster0-api" }],
                            "import": [{ "namespace": "orchestra-system", "name": "mycluster6-api" }]
                        }
                    },
                    {
                        "name": "mycluster6",
                        "cni": "calico",
                        "endpoint": { "address": "172.16.0.2", "port": 51820 },
                        "networking": {
                            "podCIDR": ["10.40.0.0/16"],
                            "serviceCIDR": "10.98.0.0/12"
                        },
                        "services": {
                            "export": [{ "namespace": "orchestra-system", "name": "mycluster6-api" }],
                            "import": [{ "namespace": "orchestra-system", "name": "mycluster0-api" }]
                        }
                    }
                ],
                "routing": {
                    "mode": "FullMesh",
                    "localPreference": true,
                    "automaticRouteDiscovery": true
                },
                "serviceDiscovery": {
                    "enabled": true,
                    "domain": "mesh.local",
                    "healthAware": true,
                    "failover": true
                },
                "observability": {
                    "enabled": true,
                    "metrics": true,
                    "tracing": true
                }
            }
        }"#
    }

    #[test]
    fn test_parse_validate_and_reconcile_mesh_cr() {
        let mut mesh: MeshResource = serde_json::from_str(sample_mesh_json()).unwrap();
        mesh.validate().unwrap();
        assert_eq!(
            mesh.api_path(),
            "/apis/mesh.orchestra.io/v1alpha1/namespaces/orchestra-system/meshes/orchestra-mesh"
        );
        assert_eq!(
            mesh_status_path("orchestra-system", "orchestra-mesh"),
            "/apis/mesh.orchestra.io/v1alpha1/namespaces/orchestra-system/meshes/orchestra-mesh/status"
        );

        let mut cp = MeshControlPlane::new();
        let status = reconcile_mesh_resource(&mut cp, &mesh).unwrap();
        assert_eq!(status.connected_clusters, 2);
        assert_eq!(status.active_tunnels, 1);
        assert_eq!(status.established_bgp_sessions, 2);
        assert_eq!(status.conditions[0].status, "True");

        // Declared exports & imports from the Mesh CR must be registered in ServiceDiscovery.
        assert!(
            cp.discovery
                .is_exported("orchestra-system", "mycluster0-api")
        );
        assert!(
            cp.discovery
                .is_exported("orchestra-system", "mycluster6-api")
        );
        assert!(
            cp.discovery
                .is_imported_by("mycluster0", "orchestra-system", "mycluster6-api")
        );
        assert!(
            cp.discovery
                .is_imported_by("mycluster6", "orchestra-system", "mycluster0-api")
        );
        let ep = cp
            .discovery
            .resolve_fqdn(
                "mycluster6-api.orchestra-system.mesh.local",
                "mycluster0",
                &cp.health,
            )
            .expect("expected resolved endpoint");
        assert_eq!(ep.cluster_name, "mycluster6");

        // Default-deny policy rejects cross-cluster access until explicitly allowed.
        assert!(
            cp.policy
                .authorize_exported(
                    "mycluster0",
                    "orchestra-system",
                    "mycluster6",
                    "orchestra-system",
                    "mycluster6-api",
                    true,
                )
                .is_err()
        );

        // Re-reconciling the same spec must be idempotent.
        let status2 = reconcile_mesh_resource(&mut cp, &mesh).unwrap();
        assert_eq!(status2.connected_clusters, 2);
        assert_eq!(status2.active_tunnels, 1);

        // Removing a cluster withdraws it on next reconcile.
        mesh.spec.clusters.pop();
        let status3 = reconcile_mesh_resource(&mut cp, &mesh).unwrap();
        assert_eq!(status3.connected_clusters, 1);
        assert_eq!(status3.active_tunnels, 0);

        // Disabling withdraws all tunnels and marks Ready=False.
        mesh.spec.enabled = false;
        let status4 = reconcile_mesh_resource(&mut cp, &mesh).unwrap();
        assert_eq!(status4.connected_clusters, 0);
        assert_eq!(status4.active_tunnels, 0);
        assert_eq!(status4.conditions[0].reason, "MeshDisabled");
    }

    #[test]
    fn test_reject_invalid_cni_and_overlapping_pod_cidr() {
        let mut bad_cni: MeshResource = serde_json::from_str(sample_mesh_json()).unwrap();
        bad_cni.spec.clusters[0].cni = "flannel".to_string();
        assert!(bad_cni.validate().is_err());

        let mut overlap: MeshResource = serde_json::from_str(sample_mesh_json()).unwrap();
        overlap.spec.clusters[1].networking.pod_cidr = vec!["10.10.128.0/17".to_string()];
        assert!(matches!(
            overlap.validate(),
            Err(MeshError::PodCidrOverlap { .. })
        ));

        let mut bad_engine: MeshResource = serde_json::from_str(sample_mesh_json()).unwrap();
        bad_engine.spec.routing.bgp = Some(MeshRoutingBgpSpec {
            enabled: true,
            engine: Some("bgpd".to_string()),
            local_asn: 64512,
            peer_asn: 64513,
            port: 1790,
        });
        assert!(bad_engine.validate().is_err());

        let mut bad_policy: MeshResource = serde_json::from_str(sample_mesh_json()).unwrap();
        bad_policy.spec.policies.push(MeshPolicyRuleSpec {
            name: "bad-action".to_string(),
            source_cluster: None,
            source_namespace: "default".to_string(),
            target_cluster: None,
            target_namespace: "payments".to_string(),
            target_service: None,
            action: "Maybe".to_string(),
        });
        assert!(bad_policy.validate().is_err());
    }
}
