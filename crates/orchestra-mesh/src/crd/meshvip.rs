//! Kubernetes `MeshVIP` CRD (`mesh.orchestra.io/v1alpha1`) types, validation,
//! IPv4 pool allocation, and reconciliation into [`MeshControlPlane`].

use crate::control_plane::MeshControlPlane;
use crate::crd::MeshCondition;
use crate::error::MeshError;
use crate::routing::engine::BgpEngine;
use crate::routing::types::messages::{BgpMessage, BgpUpdate};
use crate::service_discovery::MeshEndpoint;
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};

pub const MESH_VIP_API_VERSION: &str = "mesh.orchestra.io/v1alpha1";
pub const MESH_VIP_KIND: &str = "MeshVIP";
pub const MESH_VIP_CRD_GROUP: &str = "mesh.orchestra.io";
pub const MESH_VIP_CRD_VERSION: &str = "v1alpha1";
pub const MESH_VIP_CRD_PLURAL: &str = "meshvips";

/// Canonical Kubernetes `MeshVIP` Custom Resource.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipResource {
    pub api_version: String,
    pub kind: String,
    pub metadata: MeshVipMetadata,
    pub spec: MeshVipSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<MeshVipStatus>,
}

/// Metadata subset for `MeshVIP`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipMetadata {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_version: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub finalizers: Vec<String>,
}

/// Desired state for a cross-cluster VIP pool (`MeshVIP.spec`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipSpec {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub auto_assign: bool,
    #[serde(default = "default_namespace")]
    pub service_namespace: String,
    pub addresses: Vec<String>,
    #[serde(default)]
    pub clusters: Vec<String>,
    #[serde(default)]
    pub services: Vec<MeshVipServiceSpec>,
    #[serde(default)]
    pub advertisement: MeshVipAdvertisementSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipServiceSpec {
    pub name: String,
    #[serde(default = "default_namespace")]
    pub namespace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cluster: Option<String>,
    #[serde(
        rename = "preferredIP",
        alias = "preferredIp",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub preferred_ip: Option<String>,
    #[serde(default)]
    pub ports: Vec<MeshVipPortSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipPortSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_port: Option<u16>,
    #[serde(default = "default_protocol")]
    pub protocol: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipAdvertisementSpec {
    #[serde(default)]
    pub bgp: MeshVipBgpSpec,
    #[serde(default)]
    pub wireguard: MeshVipWireGuardSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipBgpSpec {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(rename = "localASN", alias = "localAsn", default = "default_local_asn")]
    pub local_asn: u32,
    #[serde(rename = "peerASN", alias = "peerAsn", default = "default_peer_asn")]
    pub peer_asn: u32,
    #[serde(default = "default_bgp_port")]
    pub port: u16,
    #[serde(default)]
    pub communities: Vec<String>,
}

impl Default for MeshVipBgpSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            local_asn: default_local_asn(),
            peer_asn: default_peer_asn(),
            port: default_bgp_port(),
            communities: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipWireGuardSpec {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_wg_iface")]
    pub tunnel_interface: String,
    #[serde(default = "default_wg_port")]
    pub port: u16,
}

impl Default for MeshVipWireGuardSpec {
    fn default() -> Self {
        Self {
            enabled: true,
            tunnel_interface: default_wg_iface(),
            port: default_wg_port(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipAllocation {
    pub service: String,
    pub namespace: String,
    pub cluster: String,
    pub address: String,
    pub pool: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MeshVipStatus {
    pub allocated_count: usize,
    pub total_addresses: usize,
    pub available_addresses: usize,
    pub bgp_advertised: bool,
    pub wireguard_enabled: bool,
    #[serde(default)]
    pub allocated_addresses: Vec<MeshVipAllocation>,
    #[serde(default)]
    pub conditions: Vec<MeshCondition>,
}

fn default_true() -> bool {
    true
}

fn default_namespace() -> String {
    "orchestra-system".to_string()
}

fn default_protocol() -> String {
    "TCP".to_string()
}

fn default_local_asn() -> u32 {
    64512
}

fn default_peer_asn() -> u32 {
    64513
}

fn default_bgp_port() -> u16 {
    179
}

fn default_wg_iface() -> String {
    "orch-net0".to_string()
}

fn default_wg_port() -> u16 {
    51820
}

/// Parses a single address pool entry (`"start-end"` IPv4 range or IPv4 CIDR block).
pub fn parse_pool_range(raw: &str) -> Result<(Ipv4Addr, Ipv4Addr), MeshError> {
    let entry = raw.trim();
    if let Some((start_s, end_s)) = entry.split_once('-') {
        let start = start_s.trim().parse::<Ipv4Addr>().map_err(|e| {
            MeshError::InvalidConfig(format!("invalid pool range start '{start_s}': {e}"))
        })?;
        let end = end_s.trim().parse::<Ipv4Addr>().map_err(|e| {
            MeshError::InvalidConfig(format!("invalid pool range end '{end_s}': {e}"))
        })?;
        if u32::from(start) > u32::from(end) {
            return Err(MeshError::InvalidConfig(format!(
                "invalid pool range '{entry}': start is greater than end"
            )));
        }
        Ok((start, end))
    } else if entry.contains('/') {
        let net = entry
            .parse::<Ipv4Net>()
            .map_err(|e| MeshError::InvalidConfig(format!("invalid pool CIDR '{entry}': {e}")))?;
        let start = u32::from(net.network());
        let end = u32::from(net.broadcast());
        // Skip network and broadcast addresses for subnets larger than /31.
        if net.prefix_len() < 31 {
            Ok((Ipv4Addr::from(start + 1), Ipv4Addr::from(end - 1)))
        } else {
            Ok((Ipv4Addr::from(start), Ipv4Addr::from(end)))
        }
    } else {
        let ip = entry
            .parse::<Ipv4Addr>()
            .map_err(|e| MeshError::InvalidConfig(format!("invalid pool IP '{entry}': {e}")))?;
        Ok((ip, ip))
    }
}

/// Returns total number of usable IPv4 addresses across all configured pool entries.
pub fn count_pool_addresses(entries: &[String]) -> Result<usize, MeshError> {
    let mut total: usize = 0;
    for entry in entries {
        let (start, end) = parse_pool_range(entry)?;
        let count = (u32::from(end) - u32::from(start)) as usize + 1;
        total = total.saturating_add(count);
    }
    Ok(total)
}

/// Builds the Kubernetes REST path for listing `MeshVIP` resources in a namespace.
pub fn meshvip_list_path(namespace: &str) -> String {
    format!(
        "/apis/{MESH_VIP_CRD_GROUP}/{MESH_VIP_CRD_VERSION}/namespaces/{namespace}/{MESH_VIP_CRD_PLURAL}"
    )
}

/// Builds the Kubernetes REST path for a namespaced `MeshVIP` resource.
pub fn meshvip_resource_path(namespace: &str, name: &str) -> String {
    format!("{}/{name}", meshvip_list_path(namespace))
}

/// Builds the Kubernetes REST path for patching a namespaced `MeshVIP` status subresource.
pub fn meshvip_status_path(namespace: &str, name: &str) -> String {
    format!("{}/status", meshvip_resource_path(namespace, name))
}

impl MeshVipResource {
    pub fn validate(&self) -> Result<(), MeshError> {
        if self.api_version != MESH_VIP_API_VERSION {
            return Err(MeshError::InvalidConfig(format!(
                "unsupported apiVersion '{}': expected '{MESH_VIP_API_VERSION}'",
                self.api_version
            )));
        }
        if self.kind != MESH_VIP_KIND {
            return Err(MeshError::InvalidConfig(format!(
                "unsupported kind '{}': expected '{MESH_VIP_KIND}'",
                self.kind
            )));
        }
        if self.metadata.name.trim().is_empty() {
            return Err(MeshError::InvalidConfig(
                "metadata.name must not be empty".to_string(),
            ));
        }
        if self.spec.addresses.is_empty() {
            return Err(MeshError::InvalidConfig(
                "spec.addresses must contain at least one IP range or CIDR".to_string(),
            ));
        }

        let mut parsed_pools = Vec::new();
        for entry in &self.spec.addresses {
            parsed_pools.push((entry.as_str(), parse_pool_range(entry)?));
        }

        let mut seen_services = HashSet::new();
        for svc in &self.spec.services {
            if svc.name.trim().is_empty() {
                return Err(MeshError::InvalidConfig(
                    "service name must not be empty".to_string(),
                ));
            }
            let key = (svc.namespace.as_str(), svc.name.as_str());
            if !seen_services.insert(key) {
                return Err(MeshError::InvalidConfig(format!(
                    "duplicate service '{}/{}' in MeshVIP spec",
                    svc.namespace, svc.name
                )));
            }
            if let Some(ref pref) = svc.preferred_ip {
                let ip = pref.parse::<Ipv4Addr>().map_err(|e| {
                    MeshError::InvalidConfig(format!(
                        "invalid preferredIP '{pref}' for service '{}': {e}",
                        svc.name
                    ))
                })?;
                let in_pool = parsed_pools.iter().any(|(_, (s, e))| {
                    u32::from(ip) >= u32::from(*s) && u32::from(ip) <= u32::from(*e)
                });
                if !in_pool {
                    return Err(MeshError::InvalidConfig(format!(
                        "preferredIP '{ip}' for service '{}' is outside configured address pools",
                        svc.name
                    )));
                }
            }
        }

        Ok(())
    }

    /// Allocates VIP addresses from `spec.addresses` to `spec.services`.
    pub fn allocate_addresses(&self) -> Result<Vec<MeshVipAllocation>, MeshError> {
        self.validate()?;

        let mut pools: Vec<(&str, u32, u32)> = Vec::new();
        for entry in &self.spec.addresses {
            let (s, e) = parse_pool_range(entry)?;
            pools.push((entry.as_str(), u32::from(s), u32::from(e)));
        }

        let mut used: HashSet<u32> = HashSet::new();
        let mut allocations = Vec::with_capacity(self.spec.services.len());

        // First assign services with explicit preferredIP.
        for svc in &self.spec.services {
            if let Some(ref pref) = svc.preferred_ip {
                let ip: Ipv4Addr = pref.parse().unwrap();
                let ip_u32 = u32::from(ip);
                if !used.insert(ip_u32) {
                    return Err(MeshError::InvalidConfig(format!(
                        "duplicate preferredIP '{ip}' requested by service '{}'",
                        svc.name
                    )));
                }
                let pool_name = pools
                    .iter()
                    .find(|(_, s, e)| ip_u32 >= *s && ip_u32 <= *e)
                    .map(|(p, _, _)| *p)
                    .unwrap_or_default();
                allocations.push(MeshVipAllocation {
                    service: svc.name.clone(),
                    namespace: svc.namespace.clone(),
                    cluster: svc
                        .cluster
                        .clone()
                        .unwrap_or_else(|| self.spec.clusters.first().cloned().unwrap_or_default()),
                    address: ip.to_string(),
                    pool: pool_name.to_string(),
                });
            }
        }

        // Next auto-assign remaining services from the pools.
        if self.spec.auto_assign {
            for svc in &self.spec.services {
                if svc.preferred_ip.is_some() {
                    continue;
                }
                let mut assigned = None;
                'search: for (pool_name, start, end) in &pools {
                    for candidate in *start..=*end {
                        if used.insert(candidate) {
                            assigned = Some((Ipv4Addr::from(candidate), *pool_name));
                            break 'search;
                        }
                    }
                }
                let (ip, pool_name) = assigned.ok_or_else(|| {
                    MeshError::InvalidConfig(format!(
                        "VIP address pool exhausted while allocating for '{}/{}'",
                        svc.namespace, svc.name
                    ))
                })?;
                allocations.push(MeshVipAllocation {
                    service: svc.name.clone(),
                    namespace: svc.namespace.clone(),
                    cluster: svc
                        .cluster
                        .clone()
                        .unwrap_or_else(|| self.spec.clusters.first().cloned().unwrap_or_default()),
                    address: ip.to_string(),
                    pool: pool_name.to_string(),
                });
            }
        }

        Ok(allocations)
    }

    pub fn api_path(&self) -> String {
        let ns = self
            .metadata
            .namespace
            .as_deref()
            .unwrap_or("orchestra-system");
        meshvip_resource_path(ns, &self.metadata.name)
    }
}

/// Reconciles a `MeshVIP` CR into [`MeshControlPlane`], exporting allocated VIP
/// endpoints into global service discovery and advertising `/32` VIP prefixes via BGP
/// when enabled.
pub fn reconcile_mesh_vip(
    cp: &mut MeshControlPlane,
    resource: &MeshVipResource,
) -> Result<MeshVipStatus, MeshError> {
    resource.validate()?;

    let total_addresses = count_pool_addresses(&resource.spec.addresses)?;
    if !resource.spec.enabled {
        return Ok(MeshVipStatus {
            allocated_count: 0,
            total_addresses,
            available_addresses: total_addresses,
            bgp_advertised: false,
            wireguard_enabled: false,
            allocated_addresses: Vec::new(),
            conditions: vec![MeshCondition {
                condition_type: "Ready".to_string(),
                status: "False".to_string(),
                reason: "MeshVipDisabled".to_string(),
                message: "MeshVIP spec.enabled is false".to_string(),
            }],
        });
    }

    let allocations = resource.allocate_addresses()?;
    let bgp_enabled = resource.spec.advertisement.bgp.enabled;
    let wg_enabled = resource.spec.advertisement.wireguard.enabled;
    let wg_iface = &resource.spec.advertisement.wireguard.tunnel_interface;

    for alloc in &allocations {
        let ip: IpAddr = alloc
            .address
            .parse()
            .map_err(|e| MeshError::InvalidConfig(format!("invalid allocated IP: {e}")))?;
        let port = resource
            .spec
            .services
            .iter()
            .find(|s| s.name == alloc.service && s.namespace == alloc.namespace)
            .and_then(|s| s.ports.first().map(|p| p.port))
            .unwrap_or(6443);

        if cp.registry.get(&alloc.cluster).is_some() {
            cp.export_service(
                &alloc.cluster,
                &alloc.namespace,
                &alloc.service,
                vec![MeshEndpoint {
                    cluster_name: alloc.cluster.clone(),
                    ip,
                    port,
                    protocol: "TCP".to_string(),
                    healthy: true,
                    weight: 100,
                }],
            )?;
        }

        if bgp_enabled && let IpAddr::V4(v4) = ip {
            let vip_prefix = Ipv4Net::new(v4, 32).unwrap();
            cp.dataplane
                .routing
                .frr
                .advertise_local_prefix(vip_prefix, ip, wg_iface);

            // If peering exists for this cluster and is established, record the update.
            let _ = cp.dataplane.routing.frr.handle_message(
                &alloc.cluster,
                BgpMessage::Update(BgpUpdate {
                    advertised: vec![vip_prefix],
                    next_hop: Some(ip),
                    tunnel_interface: Some(wg_iface.clone()),
                    ..Default::default()
                }),
            );
        }
    }

    let allocated_count = allocations.len();
    let available_addresses = total_addresses.saturating_sub(allocated_count);

    Ok(MeshVipStatus {
        allocated_count,
        total_addresses,
        available_addresses,
        bgp_advertised: bgp_enabled,
        wireguard_enabled: wg_enabled,
        allocated_addresses: allocations,
        conditions: vec![MeshCondition {
            condition_type: "Ready".to_string(),
            status: "True".to_string(),
            reason: "Reconciled".to_string(),
            message: format!(
                "Allocated {allocated_count}/{total_addresses} VIP(s); bgp={bgp_enabled}, wireguard={wg_enabled}"
            ),
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use orchestra_core::network::CniPlugin;
    use std::net::Ipv4Addr;

    #[test]
    fn test_meshvip_pool_allocation_and_bgp_wireguard() {
        let json = r#"{
            "apiVersion": "mesh.orchestra.io/v1alpha1",
            "kind": "MeshVIP",
            "metadata": {
                "name": "orchestra-mesh-vip",
                "namespace": "orchestra-system"
            },
            "spec": {
                "enabled": true,
                "autoAssign": true,
                "serviceNamespace": "orchestra-system",
                "addresses": ["172.24.0.200-172.24.0.203"],
                "clusters": ["mycluster0", "mycluster1"],
                "services": [
                    {
                        "name": "mycluster0-api",
                        "namespace": "orchestra-system",
                        "cluster": "mycluster0",
                        "preferredIP": "172.24.0.200",
                        "ports": [{ "name": "api", "port": 6443, "targetPort": 6443, "protocol": "TCP" }]
                    },
                    {
                        "name": "mycluster1-api",
                        "namespace": "orchestra-system",
                        "cluster": "mycluster1"
                    }
                ],
                "advertisement": {
                    "bgp": { "enabled": true, "localASN": 64512, "peerASN": 64513, "port": 179 },
                    "wireguard": { "enabled": true, "tunnelInterface": "orch-net0", "port": 51820 }
                }
            }
        }"#;

        let vip: MeshVipResource = serde_json::from_str(json).unwrap();
        assert_eq!(
            vip.api_path(),
            "/apis/mesh.orchestra.io/v1alpha1/namespaces/orchestra-system/meshvips/orchestra-mesh-vip"
        );

        let mut cp = MeshControlPlane::new();
        cp.enable();
        cp.init().unwrap();
        cp.join_cluster(
            "mycluster0",
            CniPlugin::Cilium,
            "10.33.0.0/16".parse().unwrap(),
            "10.110.0.0/12".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 24, 0, 2)),
            51820,
        )
        .unwrap();
        cp.join_cluster(
            "mycluster1",
            CniPlugin::Calico,
            "10.36.0.0/16".parse().unwrap(),
            "10.112.0.0/12".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 16, 0, 2)),
            51820,
        )
        .unwrap();

        let status = reconcile_mesh_vip(&mut cp, &vip).unwrap();
        assert_eq!(status.total_addresses, 4);
        assert_eq!(status.allocated_count, 2);
        assert_eq!(status.available_addresses, 2);
        assert!(status.bgp_advertised);
        assert!(status.wireguard_enabled);
        assert_eq!(status.allocated_addresses[0].address, "172.24.0.200");
        assert_eq!(status.allocated_addresses[1].address, "172.24.0.201");
        assert_eq!(vip.spec.advertisement.bgp.local_asn, 64512);
        assert_eq!(vip.spec.advertisement.bgp.peer_asn, 64513);
        assert!(
            cp.discovery
                .is_exported("orchestra-system", "mycluster0-api")
        );
        assert!(
            cp.discovery
                .is_exported("orchestra-system", "mycluster1-api")
        );
    }

    #[test]
    fn test_meshvip_respects_preferred_ip_and_asn_casing() {
        let json = r#"{
            "apiVersion": "mesh.orchestra.io/v1alpha1",
            "kind": "MeshVIP",
            "metadata": {
                "name": "orchestra-mesh-vip",
                "namespace": "orchestra-system"
            },
            "spec": {
                "enabled": true,
                "autoAssign": true,
                "serviceNamespace": "orchestra-system",
                "addresses": ["10.200.0.0/24"],
                "clusters": ["mycluster0", "mycluster1"],
                "services": [
                    {
                        "name": "mycluster0-api",
                        "namespace": "orchestra-system",
                        "cluster": "mycluster0",
                        "preferredIP": "10.200.0.10",
                        "ports": [{ "name": "api", "port": 6443, "targetPort": 6443, "protocol": "TCP" }]
                    },
                    {
                        "name": "mycluster1-api",
                        "namespace": "orchestra-system",
                        "cluster": "mycluster1",
                        "preferredIP": "10.200.0.11",
                        "ports": [{ "name": "api", "port": 6443, "targetPort": 6443, "protocol": "TCP" }]
                    }
                ],
                "advertisement": {
                    "bgp": { "enabled": true, "localASN": 64510, "peerASN": 64511, "port": 179 },
                    "wireguard": { "enabled": true, "tunnelInterface": "orch-net0", "port": 51820 }
                }
            }
        }"#;

        let vip: MeshVipResource = serde_json::from_str(json).unwrap();
        assert_eq!(
            vip.spec.services[0].preferred_ip.as_deref(),
            Some("10.200.0.10")
        );
        assert_eq!(
            vip.spec.services[1].preferred_ip.as_deref(),
            Some("10.200.0.11")
        );
        assert_eq!(vip.spec.advertisement.bgp.local_asn, 64510);
        assert_eq!(vip.spec.advertisement.bgp.peer_asn, 64511);

        let allocs = vip.allocate_addresses().unwrap();
        assert_eq!(allocs[0].address, "10.200.0.10");
        assert_eq!(allocs[1].address, "10.200.0.11");
    }

    #[test]
    fn test_meshvip_rejects_out_of_pool_and_duplicate_preferred_ip() {
        let mut vip = MeshVipResource {
            api_version: MESH_VIP_API_VERSION.to_string(),
            kind: MESH_VIP_KIND.to_string(),
            metadata: MeshVipMetadata {
                name: "test-vip".to_string(),
                namespace: Some("orchestra-system".to_string()),
                ..Default::default()
            },
            spec: MeshVipSpec {
                enabled: true,
                auto_assign: true,
                service_namespace: "orchestra-system".to_string(),
                addresses: vec!["10.200.0.0/30".to_string()],
                clusters: vec!["c1".to_string()],
                services: vec![MeshVipServiceSpec {
                    name: "svc-a".to_string(),
                    namespace: "orchestra-system".to_string(),
                    cluster: Some("c1".to_string()),
                    preferred_ip: Some("10.200.1.5".to_string()),
                    ports: Vec::new(),
                }],
                advertisement: MeshVipAdvertisementSpec::default(),
            },
            status: None,
        };
        assert!(vip.validate().is_err());

        vip.spec.services[0].preferred_ip = Some("10.200.0.1".to_string());
        vip.spec.services.push(MeshVipServiceSpec {
            name: "svc-b".to_string(),
            namespace: "orchestra-system".to_string(),
            cluster: Some("c1".to_string()),
            preferred_ip: Some("10.200.0.1".to_string()),
            ports: Vec::new(),
        });
        assert!(vip.allocate_addresses().is_err());
    }
}
