//! Phase 6 compatibility test matrix aligned with `meshskill.md` §20.2.
//!
//! Covers all four directional CNI provider combinations:
//! - Cilium -> Cilium
//! - Cilium -> Calico
//! - Calico -> Cilium
//! - Calico -> Calico
//!
//! Plus CIDR overlap rejection, eBPF hook protection, idempotent teardown,
//! and optional `community_mesh` federation isolation.

use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use orchestra_mesh::MeshControlPlane;
use orchestra_mesh::community_mesh::{
    DomainRoutePolicy, FederationCoordinator, FederationGateway, MeshDomain, MeshDomainProvider,
    reconcile_federation,
};
use orchestra_mesh::data_plane::hook_probe::evaluate_hook_safety;
use orchestra_mesh::data_plane::pins::{cleanup_pin_dirs_under, ensure_pin_dirs_under};
use orchestra_mesh::error::MeshError;
use orchestra_mesh::health::HealthState;
use orchestra_mesh::policy::{MeshAccessPolicy, PolicyAction};
use orchestra_mesh::provider_adapters::linux::backend::NetworkBackend;
use orchestra_mesh::reconciliation::cleanup::teardown_network_resources;
use orchestra_mesh::service_discovery::MeshEndpoint;
use orchestra_mesh::service_discovery::dns::build_dns_response;
use orchestra_mesh::tunnel::wireguard::WireGuardPeerSpec;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Mutex;

#[derive(Default)]
struct RecordingBackend {
    deleted: Mutex<Vec<String>>,
}

impl NetworkBackend for RecordingBackend {
    fn ensure_route(&self, _: Ipv4Net, _: &str, _: Option<IpAddr>) -> Result<(), MeshError> {
        Ok(())
    }
    fn delete_route(&self, destination: Ipv4Net, iface: &str) -> Result<(), MeshError> {
        self.deleted
            .lock()
            .unwrap()
            .push(format!("route:{destination}:{iface}"));
        Ok(())
    }
    fn ensure_rule(&self, _: Ipv4Net) -> Result<(), MeshError> {
        Ok(())
    }
    fn delete_rule(&self, destination: Ipv4Net) -> Result<(), MeshError> {
        self.deleted
            .lock()
            .unwrap()
            .push(format!("rule:{destination}"));
        Ok(())
    }
    fn ensure_wireguard_interface(
        &self,
        _: &str,
        _: u16,
        _: &str,
        _: u16,
    ) -> Result<(), MeshError> {
        Ok(())
    }
    fn delete_wireguard_interface(&self, iface: &str) -> Result<(), MeshError> {
        self.deleted.lock().unwrap().push(format!("iface:{iface}"));
        Ok(())
    }
    fn configure_wireguard_peer(&self, _: &str, _: &WireGuardPeerSpec) -> Result<(), MeshError> {
        Ok(())
    }
    fn remove_wireguard_peer(&self, _: &str, _: &str) -> Result<(), MeshError> {
        Ok(())
    }
}

fn encode_a_query(tx_id: u16, fqdn: &str) -> Vec<u8> {
    let mut pkt = Vec::new();
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
    for label in fqdn.split('.') {
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0);
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QTYPE A
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS IN
    pkt
}

#[test]
fn test_four_directional_cni_matrix_routes_policy_and_dns() {
    let mut mesh = MeshControlPlane::new();
    mesh.enable();
    mesh.init().unwrap();

    let cluster_defs = [
        (
            "cilium-1",
            CniPlugin::Cilium,
            "10.10.0.0/16",
            "10.96.0.0/16",
            [172, 18, 0, 11],
        ),
        (
            "cilium-2",
            CniPlugin::Cilium,
            "10.11.0.0/16",
            "10.97.0.0/16",
            [172, 18, 0, 12],
        ),
        (
            "calico-1",
            CniPlugin::Calico,
            "10.20.0.0/16",
            "10.98.0.0/16",
            [172, 19, 0, 21],
        ),
        (
            "calico-2",
            CniPlugin::Calico,
            "10.21.0.0/16",
            "10.99.0.0/16",
            [172, 19, 0, 22],
        ),
    ];

    for (name, cni, pod_cidr, svc_cidr, ip) in cluster_defs {
        mesh.join_cluster(
            name,
            cni,
            pod_cidr.parse().unwrap(),
            svc_cidr.parse().unwrap(),
            IpAddr::V4(Ipv4Addr::from(ip)),
            51820,
        )
        .unwrap();
        mesh.health
            .record_cluster_health(name, HealthState::Healthy, 4);
    }

    // Verify all 4 directional pairs have bidirectional routes (forward + return path).
    let pairs = [
        ("cilium-1", "cilium-2"),
        ("cilium-1", "calico-1"),
        ("calico-1", "cilium-1"),
        ("calico-1", "calico-2"),
    ];
    let routes = mesh.dataplane.routing.list();
    for (src, dst) in pairs {
        let forward = routes
            .iter()
            .any(|r| r.source_cluster == src && r.target_cluster == dst);
        let reverse = routes
            .iter()
            .any(|r| r.source_cluster == dst && r.target_cluster == src);
        assert!(forward, "missing forward route {src} -> {dst}");
        assert!(reverse, "missing return route {dst} -> {src}");
    }

    // Export service on calico-1 and verify DNS resolution + policy enforcement.
    mesh.export_service(
        "calico-1",
        "api",
        "orders",
        vec![MeshEndpoint {
            cluster_name: "calico-1".to_string(),
            ip: IpAddr::V4(Ipv4Addr::new(10, 20, 1, 5)),
            port: 8443,
            protocol: "TCP".to_string(),
            healthy: true,
            weight: 100,
        }],
    )
    .unwrap();

    // Default deny blocks unauthorized traffic.
    assert!(
        mesh.policy
            .authorize("cilium-1", "default", "calico-1", "api", "orders")
            .is_err()
    );
    mesh.policy.add_policy(MeshAccessPolicy {
        name: "allow-cilium-to-calico-orders".to_string(),
        source_cluster: Some("cilium-1".to_string()),
        source_namespace: "default".to_string(),
        target_cluster: Some("calico-1".to_string()),
        target_namespace: "api".to_string(),
        target_service: Some("orders".to_string()),
        action: PolicyAction::Allow,
    });
    assert!(
        mesh.policy
            .authorize("cilium-1", "default", "calico-1", "api", "orders")
            .is_ok()
    );

    let q = encode_a_query(0xCAFE, "orders.api.mesh.local");
    let resp = build_dns_response(&q, &mesh.discovery, "cilium-1", &mesh.health, 30).unwrap();
    assert_eq!(resp[3] & 0x0F, 0); // NOERROR
    assert_eq!(&resp[resp.len() - 4..], &[10, 20, 1, 5]);

    // Overlapping Pod CIDR must be rejected.
    assert!(matches!(
        mesh.join_cluster(
            "overlap",
            CniPlugin::Cilium,
            "10.20.4.0/24".parse().unwrap(),
            "10.120.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 20, 0, 1)),
            51820,
        ),
        Err(MeshError::CidrConflict { .. })
    ));

    // Provider eBPF hooks must never be replaced.
    assert!(!evaluate_hook_safety("cilium_host", "", "").safe_to_attach);
    assert!(!evaluate_hook_safety("cali999", "", "").safe_to_attach);
    assert!(evaluate_hook_safety("orch-net0", "", "").safe_to_attach);
}

#[test]
fn test_teardown_and_community_mesh_isolation() {
    // Core mesh teardown cleans only Orchestra-owned resources.
    let backend = RecordingBackend::default();
    let cidr: Ipv4Net = "10.20.0.0/16".parse().unwrap();
    let report = teardown_network_resources(&backend, "orch-net0", &[cidr], &[cidr]).unwrap();
    assert_eq!(report.routes_removed, 1);
    assert_eq!(report.rules_removed, 1);
    assert!(report.interface_deleted);
    assert!(report.errors.is_empty());

    // Pin cleanup stays confined to temp Orchestra dir.
    let tmp_root = std::env::temp_dir().join(format!("orch-mesh-pins-test-{}", std::process::id()));
    ensure_pin_dirs_under(&tmp_root).unwrap();
    std::fs::write(tmp_root.join("programs/test_prog"), b"pin").unwrap();
    let removed = cleanup_pin_dirs_under(&tmp_root).unwrap();
    assert_eq!(removed, 1);
    let _ = std::fs::remove_dir_all(&tmp_root);

    // Optional community_mesh is disabled by default and enforces route authorization.
    let mut fed = FederationCoordinator::new();
    assert!(!fed.is_enabled());
    fed.enable();
    fed.register_domain(MeshDomain {
        name: "cilium-domain".to_string(),
        provider: MeshDomainProvider::CiliumClusterMesh,
        owned_cidrs: vec!["10.50.0.0/16".parse().unwrap()],
        vrf_table: 301,
    })
    .unwrap();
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
        endpoint_ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)),
        wireguard_enabled: true,
        wireguard_port: Some(51821),
    })
    .unwrap();

    let prefix: Ipv4Net = "10.50.0.0/16".parse().unwrap();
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

    fed.disable();
    assert_eq!(reconcile_federation(&fed).cross_domain_routes, 0);
}
