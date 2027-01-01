//! Global multi-cluster service discovery (<service>.<namespace>.mesh.local).

pub mod dns;

use crate::error::MeshError;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;

/// An endpoint backing a service inside a specific cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshEndpoint {
    pub cluster_name: String,
    pub ip: IpAddr,
    pub port: u16,
    pub protocol: String,
    pub healthy: bool,
    pub weight: u16,
}

/// Service export declaration (aligned with Kubernetes Multi-Cluster Services API).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceExport {
    pub cluster_name: String,
    pub namespace: String,
    pub service_name: String,
}

/// Service import declaration into a consumer cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceImport {
    pub consumer_cluster: String,
    pub namespace: String,
    pub service_name: String,
    pub fqdn: String,
}

/// A logical global service spanning one or more clusters.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalService {
    pub name: String,
    pub namespace: String,
    pub fqdn: String,
    pub endpoints: Vec<MeshEndpoint>,
    pub exported_by: HashSet<String>,
}

impl GlobalService {
    /// Formats the global mesh DNS name: `<service>.<namespace>.mesh.local`.
    pub fn mesh_fqdn(service_name: &str, namespace: &str) -> String {
        format!("{service_name}.{namespace}.mesh.local")
    }
}

/// Global Service Registry for Orchestra Mesh.
#[derive(Debug, Clone, Default)]
pub struct ServiceDiscovery {
    services: HashMap<String, GlobalService>,
    imports: Vec<ServiceImport>,
}

impl ServiceDiscovery {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(namespace: &str, service_name: &str) -> String {
        format!("{namespace}/{service_name}")
    }

    /// Exports a cluster's service and its endpoints into the global mesh registry.
    pub fn export_service(
        &mut self,
        cluster_name: &str,
        namespace: &str,
        service_name: &str,
        endpoints: Vec<MeshEndpoint>,
    ) {
        let key = Self::key(namespace, service_name);
        let fqdn = GlobalService::mesh_fqdn(service_name, namespace);

        let svc = self.services.entry(key).or_insert_with(|| GlobalService {
            name: service_name.to_string(),
            namespace: namespace.to_string(),
            fqdn,
            endpoints: Vec::new(),
            exported_by: HashSet::new(),
        });

        svc.exported_by.insert(cluster_name.to_string());
        svc.endpoints.retain(|ep| ep.cluster_name != cluster_name);
        svc.endpoints.extend(endpoints);
    }

    /// Imports a global service into a consumer cluster.
    pub fn import_service(
        &mut self,
        consumer_cluster: &str,
        namespace: &str,
        service_name: &str,
    ) -> Result<ServiceImport, MeshError> {
        let key = Self::key(namespace, service_name);
        let svc = self
            .services
            .get(&key)
            .ok_or_else(|| MeshError::ServiceNotFound(format!("{service_name}.{namespace}")))?;

        let import = ServiceImport {
            consumer_cluster: consumer_cluster.to_string(),
            namespace: namespace.to_string(),
            service_name: service_name.to_string(),
            fqdn: svc.fqdn.clone(),
        };
        if !self.imports.contains(&import) {
            self.imports.push(import.clone());
        }
        Ok(import)
    }

    /// Removes all endpoints and exports belonging to a departing cluster.
    pub fn remove_cluster_services(&mut self, cluster_name: &str) {
        self.services.retain(|_, svc| {
            svc.exported_by.remove(cluster_name);
            svc.endpoints.retain(|ep| ep.cluster_name != cluster_name);
            !svc.exported_by.is_empty() || !svc.endpoints.is_empty()
        });
        self.imports
            .retain(|imp| imp.consumer_cluster != cluster_name);
    }

    /// Looks up a global service by namespace and name.
    pub fn get(&self, namespace: &str, service_name: &str) -> Option<&GlobalService> {
        self.services.get(&Self::key(namespace, service_name))
    }

    /// Returns true if a service is exported by at least one cluster.
    pub fn is_exported(&self, namespace: &str, service_name: &str) -> bool {
        self.get(namespace, service_name)
            .is_some_and(|svc| !svc.exported_by.is_empty())
    }

    /// Returns true if `consumer_cluster` has explicitly imported the service.
    pub fn is_imported_by(
        &self,
        consumer_cluster: &str,
        namespace: &str,
        service_name: &str,
    ) -> bool {
        self.imports.iter().any(|imp| {
            imp.consumer_cluster == consumer_cluster
                && imp.namespace == namespace
                && imp.service_name == service_name
        })
    }

    /// Parses `<service>.<namespace>.mesh.local` into `(namespace, service_name)`.
    pub fn parse_mesh_fqdn(fqdn: &str) -> Option<(&str, &str)> {
        let trimmed = fqdn.trim_end_matches('.');
        let rest = trimmed.strip_suffix(".mesh.local")?;
        let (service, namespace) = rest.split_once('.')?;
        if service.is_empty() || namespace.is_empty() || namespace.contains('.') {
            return None;
        }
        Some((namespace, service))
    }

    /// Resolves `<service>.<namespace>.mesh.local` to a healthy endpoint with
    /// local-cluster preference and cross-cluster failover.
    pub fn resolve_fqdn(
        &self,
        fqdn: &str,
        local_cluster: &str,
        health: &crate::health::HealthManager,
    ) -> Option<&MeshEndpoint> {
        let (namespace, service_name) = Self::parse_mesh_fqdn(fqdn)?;
        let svc = self.get(namespace, service_name)?;
        // Prefer healthy local endpoint first.
        if let Some(local_ep) = svc.endpoints.iter().find(|ep| {
            ep.cluster_name == local_cluster
                && ep.healthy
                && health.is_cluster_available(&ep.cluster_name)
        }) {
            return Some(local_ep);
        }
        // Failover to any healthy remote endpoint.
        svc.endpoints
            .iter()
            .find(|ep| ep.healthy && health.is_cluster_available(&ep.cluster_name))
    }

    /// Automatically expires endpoints belonging to unavailable clusters and prunes
    /// any services left with zero endpoints. Returns the number of endpoints removed.
    pub fn expire_unhealthy_endpoints(&mut self, health: &crate::health::HealthManager) -> usize {
        let mut removed = 0usize;
        self.services.retain(|_, svc| {
            let before = svc.endpoints.len();
            svc.endpoints
                .retain(|ep| ep.healthy && health.is_cluster_available(&ep.cluster_name));
            removed += before.saturating_sub(svc.endpoints.len());
            let active_clusters: HashSet<String> = svc
                .endpoints
                .iter()
                .map(|ep| ep.cluster_name.clone())
                .collect();
            svc.exported_by.retain(|c| active_clusters.contains(c));
            !svc.endpoints.is_empty()
        });
        removed
    }

    /// Lists all registered global services sorted by FQDN.
    pub fn list(&self) -> Vec<&GlobalService> {
        let mut items: Vec<&GlobalService> = self.services.values().collect();
        items.sort_by(|a, b| a.fqdn.cmp(&b.fqdn));
        items
    }
}
