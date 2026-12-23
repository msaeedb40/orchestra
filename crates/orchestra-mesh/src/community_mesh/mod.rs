//! Optional Orchestra Community Mesh — provider-mesh federation.
//!
//! **Disabled by default.** Core Orchestra Mesh never depends on this module,
//! Cilium Cluster Mesh, or Calico/Tigera native multi-cluster functionality.

pub mod cross_domain_routing;
pub mod domain;
pub mod federation;
pub mod gateway;
pub mod reconciliation;
pub mod route_authorization;

pub use cross_domain_routing::{CrossDomainRoute, CrossDomainRouter};
pub use domain::{MeshDomain, MeshDomainProvider};
pub use federation::FederationCoordinator;
pub use gateway::FederationGateway;
pub use reconciliation::{FederationReconciliationReport, reconcile_federation};
pub use route_authorization::{DomainRoutePolicy, RouteAuthorization};

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn test_community_mesh_disabled_by_default_and_isolated() {
        let mut fed = FederationCoordinator::new();
        assert!(!fed.is_enabled());

        let domain_a = MeshDomain {
            name: "cilium-domain".to_string(),
            provider: MeshDomainProvider::CiliumClusterMesh,
            owned_cidrs: vec!["10.50.0.0/16".parse().unwrap()],
            vrf_table: 301,
        };
        assert!(fed.register_domain(domain_a.clone()).is_err());

        fed.enable();
        fed.register_domain(domain_a).unwrap();
        fed.register_domain(MeshDomain {
            name: "calico-domain".to_string(),
            provider: MeshDomainProvider::CalicoMultiCluster,
            owned_cidrs: vec!["10.60.0.0/16".parse().unwrap()],
            vrf_table: 302,
        })
        .unwrap();
        fed.register_gateway(FederationGateway {
            domain: "cilium-domain".to_string(),
            name: "cilium-fed-gw".to_string(),
            endpoint_ip: IpAddr::V4(Ipv4Addr::new(172, 20, 0, 10)),
            wireguard_enabled: true,
            wireguard_port: Some(51821),
        })
        .unwrap();

        let prefix = "10.50.0.0/16".parse().unwrap();
        // Unauthorized prefix must be denied.
        assert!(
            fed.advertise_prefix("cilium-domain", "calico-domain", prefix)
                .is_err()
        );

        fed.authorization.add_policy(DomainRoutePolicy {
            source_domain: "cilium-domain".to_string(),
            target_domain: "calico-domain".to_string(),
            allowed_prefixes: vec![prefix],
        });
        let route = fed
            .advertise_prefix("cilium-domain", "calico-domain", prefix)
            .unwrap();
        assert_eq!(route.vrf_table, 302);
        assert_eq!(reconcile_federation(&fed).cross_domain_routes, 1);

        // Disabling clears federation routes cleanly.
        fed.disable();
        assert_eq!(reconcile_federation(&fed).cross_domain_routes, 0);
    }
}
