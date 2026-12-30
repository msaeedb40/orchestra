//! End-to-end heterogeneous 4-cluster Orchestra Mesh verification test.
//!
//! Validates the full Cilium <-> Calico <-> Cilium <-> Calico architecture
//! defined in `meshskill.md` without mutating any CNI-owned resources.

use orchestra_core::network::CniPlugin;
use orchestra_ebpf::{ProgramInfo, ProgramOwner, ProgramType};
use orchestra_mesh::connectivity::ConnectivityManager;
use orchestra_mesh::data_plane::MeshDataPlane;
use orchestra_mesh::data_plane::firewall::{ORCHESTRA_NFT_TABLE, render_mesh_nftables_rules};
use orchestra_mesh::data_plane::pins::{
    link_pin_path, map_pin_path, program_pin_path, validate_mesh_pin_path,
};
use orchestra_mesh::health::{HealthManager, HealthState};
use orchestra_mesh::policy::{MeshAccessPolicy, PolicyAction, PolicyManager};
use orchestra_mesh::provider_adapters::calico::CalicoAdapter;
use orchestra_mesh::provider_adapters::cilium::CiliumAdapter;
use orchestra_mesh::provider_adapters::interface::CniProviderAdapter;
use orchestra_mesh::reconciliation::MeshReconciler;
use orchestra_mesh::routing::BgpEngine;
use orchestra_mesh::routing::frr::{FrrConfig, FrrEngine};
use orchestra_mesh::routing::types::fsm::{BgpEvent, BgpState};
use orchestra_mesh::routing::types::messages::{BgpMessage, BgpUpdate};
use orchestra_mesh::service_discovery::{MeshEndpoint, ServiceDiscovery};
use orchestra_mesh::tunnel::wireguard::{parse_wg_dump, validate_orchestra_interface};
use orchestra_mesh::{MeshControlPlane, MeshError};
use std::net::{IpAddr, Ipv4Addr};

#[test]
fn test_four_cluster_heterogeneous_mesh_end_to_end() {
    // 1. Control plane & 4 heterogeneous clusters (matches mymesh.yaml topology).
    let mut mesh = MeshControlPlane::new();
    mesh.enable();
    mesh.init().unwrap();

    let clusters = [
        (
            "cluster-a",
            CniPlugin::Cilium,
            "10.10.0.0/16",
            "10.96.0.0/12",
            [192, 168, 1, 10],
        ),
        (
            "cluster-b",
            CniPlugin::Calico,
            "10.20.0.0/16",
            "10.112.0.0/12",
            [192, 168, 2, 10],
        ),
        (
            "cluster-c",
            CniPlugin::Cilium,
            "10.30.0.0/16",
            "10.128.0.0/12",
            [192, 168, 3, 10],
        ),
        (
            "cluster-d",
            CniPlugin::Calico,
            "10.40.0.0/16",
            "10.144.0.0/12",
            [192, 168, 4, 10],
        ),
    ];

    for (name, cni, pod_cidr, svc_cidr, ip) in clusters {
        mesh.join_cluster(
            name,
            cni,
            pod_cidr.parse().unwrap(),
            svc_cidr.parse().unwrap(),
            IpAddr::V4(Ipv4Addr::from(ip)),
            51820,
        )
        .unwrap();
    }

    assert_eq!(mesh.status().cluster_count, 4);
    // Full mesh across 4 clusters = 4 * 3 / 2 = 6 tunnels.
    assert_eq!(mesh.status().tunnel_count, 6);

    // Reject overlapping Pod CIDR and Service CIDR.
    assert!(matches!(
        mesh.join_cluster(
            "cluster-bad-pod",
            CniPlugin::Cilium,
            "10.20.5.0/24".parse().unwrap(),
            "10.100.0.0/12".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(192, 168, 5, 10)),
            51820,
        ),
        Err(MeshError::CidrConflict { .. })
    ));
    assert!(matches!(
        mesh.join_cluster(
            "cluster-bad-svc",
            CniPlugin::Calico,
            "10.50.0.0/16".parse().unwrap(),
            "10.128.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(192, 168, 6, 10)),
            51820,
        ),
        Err(MeshError::CidrConflict { .. })
    ));

    // 2. Provider adapters report compatible without requiring native CNI mesh or mutating CNI.
    let adapters: Vec<Box<dyn CniProviderAdapter>> = vec![
        Box::new(CiliumAdapter::new()),
        Box::new(CalicoAdapter::new()),
    ];
    for adapter in adapters {
        assert!(!adapter.capabilities().unwrap().requires_provider_mesh);
        let report = adapter.validate_compatibility().unwrap();
        assert!(report.compatible);
        assert!(report.bpf_isolated);
        assert!(!report.cni_mutated);
    }

    // 3. BGP peering, authenticated route advertisement, and clean withdrawal.
    let mut bgpd = FrrEngine::new(FrrConfig {
        local_asn: 64512,
        router_id: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
        listen_port: 1790,
        ..Default::default()
    })
    .unwrap();
    bgpd.filter
        .set_local_cidrs(vec!["10.10.0.0/16".parse().unwrap()]);

    for (name, asn, ip, pod_cidr) in [
        ("cluster-b", 64513, [192, 168, 2, 10], "10.20.0.0/16"),
        ("cluster-c", 64514, [192, 168, 3, 10], "10.30.0.0/16"),
        ("cluster-d", 64515, [192, 168, 4, 10], "10.40.0.0/16"),
    ] {
        let addr = IpAddr::V4(Ipv4Addr::from(ip));
        bgpd.add_peer(
            name,
            asn,
            addr,
            "orch-wg0",
            Some("mesh-shared-token".to_string()),
            vec![pod_cidr.parse().unwrap()],
        );
        bgpd.apply_event(name, BgpEvent::Start).unwrap();
        bgpd.apply_event(name, BgpEvent::TcpConnected).unwrap();
        bgpd.handle_message(
            name,
            BgpMessage::Open {
                asn,
                router_id: addr,
                hold_time_secs: 90,
                auth_token: Some("mesh-shared-token".to_string()),
            },
        )
        .unwrap();
        assert_eq!(
            bgpd.handle_message(name, BgpMessage::Keepalive).unwrap(),
            BgpState::Established
        );
        bgpd.handle_message(
            name,
            BgpMessage::Update(BgpUpdate {
                advertised: vec![pod_cidr.parse().unwrap()],
                ..Default::default()
            }),
        )
        .unwrap();
    }
    assert_eq!(bgpd.rib.loc_rib().len(), 3);

    // Withdraw cluster-d on leave.
    bgpd.remove_peer("cluster-d");
    assert_eq!(bgpd.rib.loc_rib().len(), 2);

    // 4. WireGuard underlay & telemetry.
    assert!(validate_orchestra_interface("orch-wg0").is_ok());
    assert!(validate_orchestra_interface("cilium_host").is_err());
    let dump = "\
local_priv\tlocal_pub\t51820\toff
peerB\t(none)\t192.168.2.10:51820\t10.20.0.0/16\t1700000100\t10240\t20480\t25
peerC\t(none)\t192.168.3.10:51820\t10.30.0.0/16\t1700000110\t5120\t6144\t25
";
    let peers = parse_wg_dump(dump);
    assert_eq!(peers.len(), 2);

    let mut health = HealthManager::new();
    let mut conn = ConnectivityManager::new();
    for (cluster, peer) in [("cluster-b", &peers[0]), ("cluster-c", &peers[1])] {
        let age = peer.handshake_age_secs(1700000120);
        assert_eq!(
            health.record_wireguard_handshake(cluster, age, 5),
            HealthState::Healthy
        );
        conn.update_tunnel_stats("cluster-a", cluster, peer.rx_bytes, peer.tx_bytes, age);
    }
    assert_eq!(conn.list().len(), 2);
    assert!(conn.list().iter().all(|l| l.connected && l.rx_bytes > 0));

    // 5. eBPF pin & firewall isolation.
    let mut dp = MeshDataPlane::new();
    dp.ebpf_programs
        .register_checked(ProgramInfo {
            name: "cilium_bpf_lxc".to_string(),
            program_type: ProgramType::TcIngress,
            target_interface: "lxc0".to_string(),
            owner: ProgramOwner::Cilium,
            is_loaded: true,
            instructions: 512,
        })
        .unwrap();
    dp.ebpf_programs
        .register_checked(ProgramInfo {
            name: "calico_bpf_tc".to_string(),
            program_type: ProgramType::TcIngress,
            target_interface: "cali0".to_string(),
            owner: ProgramOwner::Calico,
            is_loaded: true,
            instructions: 512,
        })
        .unwrap();
    let hook_pin = dp.attach_mesh_hook("orch-wg0").unwrap();
    assert!(hook_pin.starts_with("/sys/fs/bpf/orchestra/mesh/programs/"));
    assert!(program_pin_path("mesh_tc").is_ok());
    assert!(map_pin_path("mesh_tunnels").is_ok());
    assert!(link_pin_path("mesh_link").is_ok());
    assert!(validate_mesh_pin_path("/sys/fs/bpf/cilium/tc").is_err());
    assert!(validate_mesh_pin_path("/sys/fs/bpf/calico/xdp").is_err());

    let nft = render_mesh_nftables_rules("orch-wg0").unwrap();
    assert!(nft.contains(&format!("table inet {ORCHESTRA_NFT_TABLE}")));

    dp.clear();
    // Both Cilium and Calico programs remain untouched.
    assert_eq!(dp.ebpf_programs.list().len(), 2);

    // 6. Default-deny policy + <service>.<namespace>.mesh.local DNS resolution.
    let mut sd = ServiceDiscovery::new();
    sd.export_service(
        "cluster-b",
        "payments",
        "payment-api",
        vec![MeshEndpoint {
            cluster_name: "cluster-b".to_string(),
            ip: IpAddr::V4(Ipv4Addr::new(10, 20, 1, 15)),
            port: 8443,
            protocol: "TCP".to_string(),
            healthy: true,
            weight: 100,
        }],
    );
    let resolved = sd
        .resolve_fqdn("payment-api.payments.mesh.local", "cluster-a", &health)
        .unwrap();
    assert_eq!(resolved.cluster_name, "cluster-b");

    let mut policy = PolicyManager::default();
    assert!(
        policy
            .authorize_exported(
                "cluster-a",
                "frontend",
                "cluster-b",
                "payments",
                "payment-api",
                true
            )
            .is_err()
    );
    policy.add_policy(MeshAccessPolicy {
        name: "allow-frontend-payments".to_string(),
        source_cluster: Some("cluster-a".to_string()),
        source_namespace: "frontend".to_string(),
        target_cluster: Some("cluster-b".to_string()),
        target_namespace: "payments".to_string(),
        target_service: Some("payment-api".to_string()),
        action: PolicyAction::Allow,
    });
    assert!(
        policy
            .authorize_exported(
                "cluster-a",
                "frontend",
                "cluster-b",
                "payments",
                "payment-api",
                true
            )
            .is_ok()
    );
    assert!(
        policy
            .authorize_exported(
                "cluster-a",
                "frontend",
                "cluster-b",
                "payments",
                "unexported-svc",
                false
            )
            .is_err()
    );

    // 7. Reconcile and leave.
    let mut reconciler = MeshReconciler::new();
    let rec = reconciler.reconcile_once(
        mesh.status().cluster_count,
        mesh.status().tunnel_count,
        bgpd.rib.loc_rib().len(),
        Vec::new(),
    );
    assert_eq!(rec.clusters_reconciled, 4);
    assert_eq!(rec.tunnels_verified, 6);
    assert_eq!(rec.routes_synced, 2);

    mesh.leave_cluster("cluster-d").unwrap();
    assert_eq!(mesh.status().cluster_count, 3);
    assert_eq!(mesh.status().tunnel_count, 3);
}
