//! Federation coordinator linking provider-managed domains (disabled by default).

use super::cross_domain_routing::{CrossDomainRoute, CrossDomainRouter};
use super::domain::MeshDomain;
use super::gateway::FederationGateway;
use super::route_authorization::RouteAuthorization;
use crate::error::MeshError;
use ipnet::Ipv4Net;
use std::collections::HashMap;

/// Optional Orchestra Community Mesh federation coordinator.
///
/// Core Orchestra Mesh must never depend on this component. It is disabled by
/// default and only mutates federation-owned state when explicitly enabled.
#[derive(Debug, Clone, Default)]
pub struct FederationCoordinator {
    enabled: bool,
    pub domains: HashMap<String, MeshDomain>,
    pub gateways: HashMap<String, FederationGateway>,
    pub authorization: RouteAuthorization,
    pub router: CrossDomainRouter,
}

impl FederationCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn enable(&mut self) {
        self.enabled = true;
    }

    pub fn disable(&mut self) {
        self.enabled = false;
        self.router.clear();
    }

    pub fn register_domain(&mut self, domain: MeshDomain) -> Result<(), MeshError> {
        if !self.enabled {
            return Err(MeshError::InvalidConfig(
                "community_mesh is disabled".to_string(),
            ));
        }
        if let Some(existing) = self
            .domains
            .values()
            .find(|d| d.name != domain.name && d.vrf_table == domain.vrf_table)
        {
            return Err(MeshError::InvalidConfig(format!(
                "VRF table {} for domain '{}' conflicts with domain '{}'",
                domain.vrf_table, domain.name, existing.name
            )));
        }
        self.domains.insert(domain.name.clone(), domain);
        Ok(())
    }

    pub fn register_gateway(&mut self, gateway: FederationGateway) -> Result<(), MeshError> {
        if !self.enabled {
            return Err(MeshError::InvalidConfig(
                "community_mesh is disabled".to_string(),
            ));
        }
        if !self.domains.contains_key(&gateway.domain) {
            return Err(MeshError::InvalidConfig(format!(
                "cannot register gateway '{}' for unregistered domain '{}'",
                gateway.name, gateway.domain
            )));
        }
        self.gateways.insert(gateway.domain.clone(), gateway);
        Ok(())
    }

    /// Exchanges a prefix between two registered domains only if authorized.
    pub fn advertise_prefix(
        &mut self,
        source_domain: &str,
        target_domain: &str,
        prefix: Ipv4Net,
    ) -> Result<CrossDomainRoute, MeshError> {
        if !self.enabled {
            return Err(MeshError::InvalidConfig(
                "community_mesh is disabled".to_string(),
            ));
        }
        if !self
            .authorization
            .is_authorized(source_domain, target_domain, &prefix)
        {
            return Err(MeshError::PolicyDenied(format!(
                "prefix '{prefix}' is not authorized for federation {source_domain} -> {target_domain}"
            )));
        }
        let target = self.domains.get(target_domain).ok_or_else(|| {
            MeshError::InvalidConfig(format!("unknown target domain '{target_domain}'"))
        })?;
        let gw = self.gateways.get(source_domain).ok_or_else(|| {
            MeshError::InvalidConfig(format!("no federation gateway for '{source_domain}'"))
        })?;

        let route = CrossDomainRoute {
            source_domain: source_domain.to_string(),
            target_domain: target_domain.to_string(),
            prefix,
            gateway_name: gw.name.clone(),
            vrf_table: target.vrf_table,
        };
        self.router.install_route(route.clone());
        Ok(route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::community_mesh::domain::MeshDomainProvider;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn test_rejects_vrf_collision_and_orphan_gateway() {
        let mut fed = FederationCoordinator::new();
        fed.enable();

        fed.register_domain(MeshDomain {
            name: "domain-a".to_string(),
            provider: MeshDomainProvider::CiliumClusterMesh,
            owned_cidrs: vec!["10.50.0.0/16".parse().unwrap()],
            vrf_table: 301,
        })
        .unwrap();

        // Colliding VRF table rejected.
        assert!(
            fed.register_domain(MeshDomain {
                name: "domain-b".to_string(),
                provider: MeshDomainProvider::CalicoMultiCluster,
                owned_cidrs: vec!["10.60.0.0/16".parse().unwrap()],
                vrf_table: 301,
            })
            .is_err()
        );

        // Gateway for unregistered domain rejected.
        assert!(
            fed.register_gateway(FederationGateway {
                domain: "unknown-domain".to_string(),
                name: "orphan-gw".to_string(),
                endpoint_ip: IpAddr::V4(Ipv4Addr::new(172, 20, 0, 99)),
                wireguard_enabled: true,
                wireguard_port: Some(51821),
            })
            .is_err()
        );
    }
}
