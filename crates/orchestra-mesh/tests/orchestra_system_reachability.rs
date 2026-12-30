//! Phase 15 integration test: bidirectional cross-CNI reachability for
//! `orchestra-system` services and `MeshVIP` allocations across Cilium
//! (`mycluster0`) and Calico (`mycluster1`).

use orchestra_core::network::CniPlugin;
use orchestra_mesh::MeshControlPlane;
use orchestra_mesh::crd::meshvip::{
    MESH_VIP_API_VERSION, MESH_VIP_KIND, MeshVipAdvertisementSpec, MeshVipBgpSpec, MeshVipMetadata,
    MeshVipPortSpec, MeshVipResource, MeshVipServiceSpec, MeshVipSpec, MeshVipWireGuardSpec,
    reconcile_mesh_vip,
};
use orchestra_mesh::data_plane::firewall::{
    ORCHESTRA_NFT_TABLE, render_atomic_mesh_nftables_script,
};
use orchestra_mesh::data_plane::firewall::{ORCHESTRA_NFT_TABLE, render_atomic_mesh_nftables_script};
use orchestra_mesh::health::HealthState;
use orchestra_mesh::policy::{MeshAccessPolicy, PolicyAction};
use orchestra_mesh::provider_adapters::calico::validation::validate_calico_bgp_port;
use orchestra_mesh::routing::{BgpEngine, FrrConfig, FrrEngine};
use orchestra_mesh::service_discovery::MeshEndpoint;
use orchestra_mesh::service_discovery::dns::{build_dns_response, is_mesh_local_domain};
use orchestra_mesh::tunnel::wireguard::{compute_tunnel_mtu, validate_no_endpoint_recursion};
use std::net::{IpAddr, Ipv4Addr};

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
fn test_orchestra_system_services_reachable_across_cilium_and_calico() {
    let mut mesh = MeshControlPlane::new();
    mesh.tunnel_interface = "orch-net0".to_string();
    mesh.enable();
    mesh.init().unwrap();

    // Register Cilium (mycluster0) and Calico (mycluster1) matching mymesh.yaml.
    mesh.join_cluster(
        "mycluster0",
        CniPlugin::Cilium,
        "10.24.0.0/16".parse().unwrap(),
        "10.110.0.0/12".parse().unwrap(),
        IpAddr::V4(Ipv4Addr::new(172, 24, 0, 3)),
        51820,
    )
    .unwrap();
    mesh.join_cluster(
        "mycluster1",
        CniPlugin::Calico,
        "10.36.0.0/16".parse().unwrap(),
        "10.112.0.0/12".parse().unwrap(),
        IpAddr::V4(Ipv4Addr::new(172, 24, 0, 4)),
        51820,
    )
    .unwrap();

    mesh.health
        .record_cluster_health("mycluster0", HealthState::Healthy, 2);
    mesh.health
        .record_cluster_health("mycluster1", HealthState::Healthy, 3);

    // Phase 15.3: Guard BGP port against Calico collision (port 179 rejected, 1790 allowed).
    assert!(validate_calico_bgp_port(179).is_err());
    assert!(validate_calico_bgp_port(1790).is_ok());

    // Phase 15.3: Verify tunnel MTU and anti-recursion for underlay endpoints.
    assert_eq!(compute_tunnel_mtu(1500, false).unwrap(), 1440);
    validate_no_endpoint_recursion(
        IpAddr::V4(Ipv4Addr::new(172, 24, 0, 3)),
        &["10.36.0.0/16".to_string(), "10.201.0.51/32".to_string()],
    )
    .unwrap();
    validate_no_endpoint_recursion(
        IpAddr::V4(Ipv4Addr::new(172, 24, 0, 4)),
        &["10.24.0.0/16".to_string(), "10.201.0.50/32".to_string()],
    )
    .unwrap();

    // Phase 15.3: Reconcile MeshVIP resource matching mymeshvip.yaml.
    let vip = MeshVipResource {
        api_version: MESH_VIP_API_VERSION.to_string(),
        kind: MESH_VIP_KIND.to_string(),
        metadata: MeshVipMetadata {
            name: "orchestra-mesh-vip".to_string(),
            namespace: Some("orchestra-system".to_string()),
            ..Default::default()
        },
        spec: MeshVipSpec {
            enabled: true,
            auto_assign: true,
            service_namespace: "orchestra-system".to_string(),
            addresses: vec!["10.201.0.0/24".to_string()],
            clusters: vec!["mycluster0".to_string(), "mycluster1".to_string()],
            services: vec![
                MeshVipServiceSpec {
                    name: "mycluster0-api".to_string(),
                    namespace: "orchestra-system".to_string(),
                    cluster: Some("mycluster0".to_string()),
                    preferred_ip: Some("10.201.0.50".to_string()),
                    ports: vec![MeshVipPortSpec {
                        name: Some("api".to_string()),
                        port: 6443,
                        target_port: Some(6443),
                        protocol: "TCP".to_string(),
                    }],
                },
                MeshVipServiceSpec {
                    name: "mycluster1-api".to_string(),
                    namespace: "orchestra-system".to_string(),
                    cluster: Some("mycluster1".to_string()),
                    preferred_ip: Some("10.201.0.51".to_string()),
                    ports: vec![MeshVipPortSpec {
                        name: Some("api".to_string()),
                        port: 6443,
                        target_port: Some(6443),
                        protocol: "TCP".to_string(),
                    }],
                },
            ],
            advertisement: MeshVipAdvertisementSpec {
                bgp: MeshVipBgpSpec {
                    enabled: true,
                    local_asn: 64512,
                    peer_asn: 64513,
                    port: 1790,
                    communities: vec![],
                },
                wireguard: MeshVipWireGuardSpec {
                    enabled: true,
                    tunnel_interface: "orch-net0".to_string(),
                    port: 51820,
                },
            },
        },
        status: None,
    };

    let vip_status = reconcile_mesh_vip(&mut mesh, &vip).unwrap();
    assert_eq!(vip_status.allocated_count, 2);
    assert!(
        vip_status
            .allocated_addresses
            .iter()
            .any(|a| a.service == "mycluster0-api" && a.address == "10.201.0.50")
    );
    assert!(
        vip_status
            .allocated_addresses
            .iter()
            .any(|a| a.service == "mycluster1-api" && a.address == "10.201.0.51")
    );

    // Phase 15.2: Symmetric export and import of orchestra-system API services.
    mesh.export_service(
        "mycluster0",
        "orchestra-system",
        "mycluster0-api",
        vec![MeshEndpoint {
            cluster_name: "mycluster0".to_string(),
            ip: IpAddr::V4(Ipv4Addr::new(10, 201, 0, 50)),
            port: 6443,
            protocol: "TCP".to_string(),
            healthy: true,
            weight: 100,
        }],
    )
    .unwrap();
    mesh.export_service(
        "mycluster1",
        "orchestra-system",
        "mycluster1-api",
        vec![MeshEndpoint {
            cluster_name: "mycluster1".to_string(),
            ip: IpAddr::V4(Ipv4Addr::new(10, 201, 0, 51)),
            port: 6443,
            protocol: "TCP".to_string(),
            healthy: true,
            weight: 100,
        }],
    )
    .unwrap();
    mesh.discovery
        .import_service("mycluster0", "orchestra-system", "mycluster1-api")
        .unwrap();
    mesh.discovery
        .import_service("mycluster1", "orchestra-system", "mycluster0-api")
        .unwrap();

    // Phase 15.4: Bidirectional allow policy for orchestra-system <-> orchestra-system
    // while keeping default-deny for unauthorized namespaces.
    mesh.policy.add_policy(MeshAccessPolicy {
        name: "allow-orchestra-system-bidirectional".to_string(),
        source_cluster: Some("*".to_string()),
        source_namespace: "orchestra-system".to_string(),
        target_cluster: Some("*".to_string()),
        target_namespace: "orchestra-system".to_string(),
        target_service: None,
        action: PolicyAction::Allow,
    });

    let c0_to_c1 = mesh
        .policy
        .authorize_exported_and_imported(
            "mycluster0",
            "orchestra-system",
            "mycluster1",
            "orchestra-system",
            "mycluster1-api",
            true,
            true,
        )
        .unwrap();
    assert_eq!(c0_to_c1.action, PolicyAction::Allow);

    let c1_to_c0 = mesh
        .policy
        .authorize_exported_and_imported(
            "mycluster1",
            "orchestra-system",
            "mycluster0",
            "orchestra-system",
            "mycluster0-api",
            true,
            true,
        )
        .unwrap();
    assert_eq!(c1_to_c0.action, PolicyAction::Allow);

    // Unauthorized namespace stays blocked.
    assert!(
        mesh.policy
            .authorize_exported_and_imported(
                "mycluster0",
                "untrusted",
                "mycluster1",
                "orchestra-system",
                "mycluster1-api",
                true,
                true,
            )
            .is_err()
    );

    // Phase 15.5: DNS resolution from both CNIs without hijacking cluster.local.
    assert!(!is_mesh_local_domain(
        "kubernetes.default.svc.cluster.local"
    ));
    let q_c1 = encode_a_query(0x1111, "mycluster1-api.orchestra-system.mesh.local");
    let r_c1 = build_dns_response(&q_c1, &mesh.discovery, "mycluster0", &mesh.health, 30).unwrap();
    assert_eq!(&r_c1[r_c1.len() - 4..], &[10, 201, 0, 51]);

    let q_c0 = encode_a_query(0x2222, "mycluster0-api.orchestra-system.mesh.local");
    let r_c0 = build_dns_response(&q_c0, &mesh.discovery, "mycluster1", &mesh.health, 30).unwrap();
    assert_eq!(&r_c0[r_c0.len() - 4..], &[10, 201, 0, 50]);

    // Phase 15.6 & 15.7: Verify symmetric bidirectional forwarding path between Cilium & Calico.
    let path = mesh.dataplane.forwarding.verify_bidirectional_path(
        &mesh.dataplane.routing,
        "mycluster0",
        Ipv4Addr::new(10, 24, 1, 10),
        "mycluster1",
        Ipv4Addr::new(10, 36, 2, 20),
    );
    assert!(path.symmetric, "expected symmetric path: {}", path.reason);

    // Local access from each cluster to its own orchestra-system API VIP.
    let r_local_c0 =
        build_dns_response(&q_c0, &mesh.discovery, "mycluster0", &mesh.health, 30).unwrap();
    assert_eq!(&r_local_c0[r_local_c0.len() - 4..], &[10, 201, 0, 50]);
    let r_local_c1 =
        build_dns_response(&q_c1, &mesh.discovery, "mycluster1", &mesh.health, 30).unwrap();
    assert_eq!(&r_local_c1[r_local_c1.len() - 4..], &[10, 201, 0, 51]);

    // Isolated nftables forwarding script scoped strictly to `inet orchestra_mesh` on `orch-net0`.
    let nft = render_atomic_mesh_nftables_script("orch-net0").unwrap();
    assert!(nft.contains(&format!("table inet {ORCHESTRA_NFT_TABLE}")));
    assert!(nft.contains("iifname \"orch-net0\" counter accept"));
    assert!(nft.contains("oifname \"orch-net0\" counter accept"));

    // FRR engine config rendering with /32 VIP prefixes on isolated port 1790.
    let mut frr = FrrEngine::new(FrrConfig {
        local_asn: 64512,
        router_id: IpAddr::V4(Ipv4Addr::new(172, 24, 0, 3)),
        listen_port: 1790,
        ..Default::default()
    })
    .unwrap();
    frr.advertise_local_prefix(
        "10.201.0.50/32".parse().unwrap(),
        IpAddr::V4(Ipv4Addr::new(172, 24, 0, 3)),
        "orch-net0",
    );
    frr.add_peer(
        "mycluster1",
        64513,
        IpAddr::V4(Ipv4Addr::new(172, 24, 0, 4)),
        "orch-net0",
        None,
        vec![
            "10.36.0.0/16".parse().unwrap(),
            "10.201.0.51/32".parse().unwrap(),
        ],
    );
    let frr_conf = frr.render_config();
    assert!(frr_conf.contains("bgp listen-port 1790"));
    assert!(frr_conf.contains("network 10.201.0.50/32"));
    assert!(frr_conf.contains("permit 10.201.0.51/32"));

    // Readiness reflects Unhealthy peer when mycluster1 drops.
    assert!(mesh.health.readiness_summary().ready);
    mesh.health
        .record_cluster_health("mycluster1", HealthState::Unhealthy, 0);
    let degraded = mesh.health.readiness_summary();
    assert!(!degraded.ready);
    assert_eq!(degraded.unhealthy_clusters, 1);
    let r_down =
        build_dns_response(&q_c1, &mesh.discovery, "mycluster0", &mesh.health, 30).unwrap();
    assert_eq!(r_down[3] & 0x0F, 3); // RCODE_NXDOMAIN when only endpoint cluster is unhealthy
}
