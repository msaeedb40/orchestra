//! Orchestra Mesh — CNI-agnostic, eBPF-powered multi-cluster networking system.
//!
//! Connects heterogeneous Kubernetes clusters (Cilium or Calico) without
//! depending on Cilium Cluster Mesh or Calico's native multi-cluster mesh.

pub mod agent;
pub mod cluster_registry;
pub mod community_mesh;
pub mod connectivity;
#[cfg(feature = "custom-conntrack")]
pub mod conntrack;
pub mod control_plane;
pub mod crd;
pub mod data_plane;
pub mod encapsulation;
pub mod encryption;
pub mod error;
pub mod forwarding;
pub mod health;
pub mod identity;
pub mod load_balancing;
pub mod observability;
pub mod policy;
pub mod provider_adapters;
pub mod reconciliation;
pub mod routing;
pub mod service_discovery;
pub mod trust;
pub mod tunnel;

pub use control_plane::MeshControlPlane;
pub use error::MeshError;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::HealthState;
    use crate::policy::{MeshAccessPolicy, PolicyAction};
    use crate::service_discovery::MeshEndpoint;
    use orchestra_core::network::CniPlugin;
    use orchestra_ebpf::{ProgramInfo, ProgramOwner, ProgramType};
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn test_heterogeneous_cilium_calico_mesh_lifecycle() {
        let mut mesh = MeshControlPlane::new();

        // Must enable and init before joining.
        assert!(mesh.init().is_err());
        mesh.enable();
        mesh.init().unwrap();

        mesh.join_cluster(
            "cluster-a",
            CniPlugin::Cilium,
            "10.244.0.0/16".parse().unwrap(),
            "10.96.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            51820,
        )
        .unwrap();

        mesh.join_cluster(
            "cluster-b",
            CniPlugin::Calico,
            "10.245.0.0/16".parse().unwrap(),
            "10.97.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 19, 0, 2)),
            51820,
        )
        .unwrap();

        let status = mesh.status();
        assert!(status.enabled);
        assert!(status.initialized);
        assert_eq!(status.cluster_count, 2);
        assert_eq!(status.tunnel_count, 1);
        assert_eq!(status.route_count, 2);

        // Export same logical service from both Cilium and Calico clusters.
        mesh.export_service(
            "cluster-a",
            "payments",
            "checkout",
            vec![MeshEndpoint {
                cluster_name: "cluster-a".to_string(),
                ip: IpAddr::V4(Ipv4Addr::new(10, 244, 1, 10)),
                port: 8080,
                protocol: "TCP".to_string(),
                healthy: true,
                weight: 100,
            }],
        )
        .unwrap();

        mesh.export_service(
            "cluster-b",
            "payments",
            "checkout",
            vec![MeshEndpoint {
                cluster_name: "cluster-b".to_string(),
                ip: IpAddr::V4(Ipv4Addr::new(10, 245, 2, 20)),
                port: 8080,
                protocol: "TCP".to_string(),
                healthy: true,
                weight: 100,
            }],
        )
        .unwrap();

        let svc = mesh.discovery.get("payments", "checkout").unwrap();
        assert_eq!(svc.fqdn, "checkout.payments.mesh.local");

        // Local-cluster preference selects cluster-a first.
        let selected = mesh
            .load_balancer
            .select_endpoint(svc, "cluster-a", &mesh.health)
            .unwrap();
        assert_eq!(selected.cluster_name, "cluster-a");

        // When cluster-a becomes unhealthy, failover selects cluster-b.
        mesh.health
            .record_cluster_health("cluster-a", HealthState::Unhealthy, 0);
        let failover = mesh
            .load_balancer
            .select_endpoint(svc, "cluster-a", &mesh.health)
            .unwrap();
        assert_eq!(failover.cluster_name, "cluster-b");

        // Policy enforcement.
        mesh.policy.add_policy(MeshAccessPolicy {
            name: "deny-prod-db".to_string(),
            source_cluster: Some("cluster-a".to_string()),
            source_namespace: "default".to_string(),
            target_cluster: Some("cluster-b".to_string()),
            target_namespace: "db".to_string(),
            target_service: None,
            action: PolicyAction::Deny,
        });
        assert!(
            mesh.policy
                .authorize("cluster-a", "default", "cluster-b", "db", "postgres")
                .is_err()
        );

        // Leaving removes cluster-b, its tunnels, routes, and endpoints.
        mesh.leave_cluster("cluster-b").unwrap();
        assert_eq!(mesh.status().cluster_count, 1);
        assert_eq!(mesh.status().tunnel_count, 0);
        assert_eq!(mesh.status().route_count, 0);
    }

    #[test]
    fn test_mesh_dataplane_preserves_cni_ebpf_programs() {
        let mut dp = data_plane::MeshDataPlane::new();
        dp.ebpf_programs
            .register_checked(ProgramInfo {
                name: "cilium_bpf_lxc".to_string(),
                program_type: ProgramType::TcIngress,
                target_interface: "lxc0".to_string(),
                owner: ProgramOwner::Cilium,
                is_loaded: true,
                instructions: 1024,
            })
            .unwrap();

        dp.attach_mesh_hook("orch-wg0").unwrap();
        assert_eq!(dp.ebpf_programs.list().len(), 2);

        dp.clear();
        // Orchestra hook removed, Cilium program untouched.
        assert_eq!(dp.ebpf_programs.list().len(), 1);
        assert_eq!(dp.ebpf_programs.list()[0].name, "cilium_bpf_lxc");
    }

    #[test]
    fn test_provider_adapters_share_neutral_interface_and_bpf_isolation() {
        use crate::provider_adapters::calico::CalicoAdapter;
        use crate::provider_adapters::cilium::CiliumAdapter;
        use crate::provider_adapters::compatibility::{
            ORCHESTRA_MESH_BPF_ROOT, is_isolated_orchestra_bpf_path,
        };
        use crate::provider_adapters::interface::CniProviderAdapter;

        let adapters: Vec<Box<dyn CniProviderAdapter>> = vec![
            Box::new(CiliumAdapter::new()),
            Box::new(CalicoAdapter::new()),
        ];

        for adapter in adapters {
            let caps = adapter.capabilities().unwrap();
            assert!(!caps.requires_provider_mesh);

            let report = adapter.validate_compatibility().unwrap();
            assert!(report.compatible);
            assert!(report.bpf_isolated);
            assert!(!report.cni_mutated);

            let info = adapter.network_info().unwrap();
            assert_eq!(info.provider, adapter.provider());
        }

        assert!(is_isolated_orchestra_bpf_path(ORCHESTRA_MESH_BPF_ROOT));
        assert!(is_isolated_orchestra_bpf_path(
            "/sys/fs/bpf/orchestra/mesh/programs"
        ));
        assert!(!is_isolated_orchestra_bpf_path("/sys/fs/bpf/cilium/tc"));
        assert!(!is_isolated_orchestra_bpf_path("/sys/fs/bpf/calico/xdp"));
        assert!(!is_isolated_orchestra_bpf_path("/sys/fs/bpf/other"));
    }

    #[test]
    fn test_linux_route_parser_and_interface_classification() {
        use crate::provider_adapters::linux::interfaces::{
            is_calico_interface, is_cilium_interface, is_orchestra_mesh_interface,
        };
        use crate::provider_adapters::linux::routes::parse_proc_net_route;

        assert!(is_cilium_interface("cilium_host"));
        assert!(is_cilium_interface("lxc12345"));
        assert!(!is_cilium_interface("cali12345"));

        assert!(is_calico_interface("cali12345"));
        assert!(is_calico_interface("tunl0"));
        assert!(is_calico_interface("vxlan.calico"));

        assert!(is_orchestra_mesh_interface("orch-wg0"));
        assert!(!is_orchestra_mesh_interface("eth0"));

        let sample = "\
Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT
eth0\t00000000\t010011AC\t0003\t0\t0\t0\t00000000\t0\t0\t0
orch-wg0\t0000140A\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0
";
        let routes = parse_proc_net_route(sample);
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].destination.to_string(), "0.0.0.0/0");
        assert_eq!(routes[0].gateway.unwrap().to_string(), "172.17.0.1");
        assert_eq!(routes[1].destination.to_string(), "10.20.0.0/16");
        assert!(routes[1].gateway.is_none());
        assert_eq!(routes[1].output_interface.as_deref(), Some("orch-wg0"));
    }

    #[test]
    fn test_mesh_agent_checks_compatibility_on_start() {
        let mut agent = agent::MeshAgent::new(agent::MeshAgentConfig {
            cluster_name: "cluster-a".to_string(),
            cni: CniPlugin::Cilium,
            tunnel_interface: "orch-wg0".to_string(),
        });
        let report = agent.check_compatibility().unwrap();
        assert!(report.compatible);
        assert!(!report.cni_mutated);
        agent.start().unwrap();
        assert!(agent.running);
        assert!(agent.last_compatibility_report.is_some());
        agent.stop();
        assert!(!agent.running);
    }

    #[test]
    fn test_cluster_registry_rejects_overlapping_pod_and_service_cidrs() {
        let mut mesh = MeshControlPlane::new();
        mesh.enable();
        mesh.init().unwrap();

        mesh.join_cluster(
            "cluster-a",
            CniPlugin::Cilium,
            "10.10.0.0/16".parse().unwrap(),
            "10.96.0.0/12".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
            51820,
        )
        .unwrap();

        // Overlapping Pod CIDR must fail.
        let pod_err = mesh
            .join_cluster(
                "cluster-pod-conflict",
                CniPlugin::Calico,
                "10.10.1.0/24".parse().unwrap(),
                "10.97.0.0/12".parse().unwrap(),
                IpAddr::V4(Ipv4Addr::new(192, 168, 2, 10)),
                51820,
            )
            .unwrap_err();
        assert!(matches!(pod_err, MeshError::CidrConflict { .. }));

        // Overlapping Service CIDR must fail.
        let svc_err = mesh
            .join_cluster(
                "cluster-svc-conflict",
                CniPlugin::Calico,
                "10.20.0.0/16".parse().unwrap(),
                "10.96.0.0/16".parse().unwrap(),
                IpAddr::V4(Ipv4Addr::new(192, 168, 3, 10)),
                51820,
            )
            .unwrap_err();
        assert!(matches!(svc_err, MeshError::CidrConflict { .. }));
    }

    #[test]
    fn test_wireguard_interface_guard_and_dump_telemetry() {
        use crate::tunnel::wireguard::{parse_wg_dump, validate_orchestra_interface};

        assert!(validate_orchestra_interface("orch-wg0").is_ok());
        assert!(validate_orchestra_interface("cilium_wg0").is_err());
        assert!(validate_orchestra_interface("vxlan.calico").is_err());

        let dump = "\
privkey\tpubkey\t51820\toff
peerPubKeyBase64=\t(none)\t192.168.2.10:51820\t10.20.0.0/16\t1700000000\t4096\t8192\t25
";
        let stats = parse_wg_dump(dump);
        assert_eq!(stats.len(), 1);
        let p = &stats[0];
        assert_eq!(p.public_key, "peerPubKeyBase64=");
        assert_eq!(p.endpoint.as_deref(), Some("192.168.2.10:51820"));
        assert_eq!(p.allowed_ips, vec!["10.20.0.0/16"]);
        assert_eq!(p.rx_bytes, 4096);
        assert_eq!(p.tx_bytes, 8192);
        assert_eq!(p.persistent_keepalive, Some(25));
        assert_eq!(p.handshake_age_secs(1700000045), Some(45));

        let mut health = health::HealthManager::new();
        assert_eq!(
            health.record_wireguard_handshake("cluster-b", p.handshake_age_secs(1700000045), 12),
            HealthState::Healthy
        );
        assert_eq!(
            health.record_wireguard_handshake("cluster-b", Some(240), 12),
            HealthState::Degraded
        );
        assert_eq!(
            health.record_wireguard_handshake("cluster-b", Some(400), 12),
            HealthState::Unhealthy
        );

        let mut conn = connectivity::ConnectivityManager::new();
        conn.update_tunnel_stats("cluster-a", "cluster-b", p.rx_bytes, p.tx_bytes, Some(45));
        let links = conn.list();
        assert_eq!(links.len(), 1);
        assert!(links[0].connected);
        assert_eq!(links[0].rx_bytes, 4096);
        assert_eq!(links[0].tx_bytes, 8192);
    }

    #[test]
    fn test_trust_manager_zero_downtime_key_rotation() {
        let mut tm = trust::TrustManager::new();
        tm.register_bundle("cluster-a", "old-key");
        assert!(tm.verify_peer("cluster-a", "old-key").is_ok());

        tm.rotate_bundle("cluster-a", "new-key").unwrap();
        // Both keys accepted during grace window.
        assert!(tm.verify_peer("cluster-a", "old-key").is_ok());
        assert!(tm.verify_peer("cluster-a", "new-key").is_ok());

        tm.finalize_rotation("cluster-a").unwrap();
        assert!(tm.verify_peer("cluster-a", "old-key").is_err());
        assert!(tm.verify_peer("cluster-a", "new-key").is_ok());
    }

    #[test]
    fn test_frr_bgpd_fsm_auth_route_filtering_and_withdrawal() {
        use crate::routing::BgpEngine;
        use crate::routing::frr::{FrrConfig, FrrEngine};
        use crate::routing::types::fsm::{BgpEvent, BgpState};
        use crate::routing::types::messages::{
            BgpMessage, BgpMessageType, BgpUpdate, decode_header, encode_header,
        };

        // Header framing round-trip.
        let hdr = encode_header(BgpMessageType::Keepalive, 0).unwrap();
        assert_eq!(decode_header(&hdr).unwrap(), (BgpMessageType::Keepalive, 0));

        let mut bgpd = FrrEngine::new(FrrConfig {
            local_asn: 64512,
            router_id: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
            listen_port: 1790,
            ..Default::default()
        })
        .unwrap();
        bgpd.filter
            .set_local_cidrs(vec!["10.10.0.0/16".parse().unwrap()]);

        bgpd.add_peer(
            "cluster-b",
            64513,
            IpAddr::V4(Ipv4Addr::new(192, 168, 2, 10)),
            "orch-wg0",
            Some("secret-token".to_string()),
            vec!["10.20.0.0/16".parse().unwrap()],
        );

        assert_eq!(
            bgpd.apply_event("cluster-b", BgpEvent::Start).unwrap(),
            BgpState::Connect
        );
        assert_eq!(
            bgpd.apply_event("cluster-b", BgpEvent::TcpConnected)
                .unwrap(),
            BgpState::OpenSent
        );

        // Wrong auth token must fail.
        assert!(
            bgpd.handle_message(
                "cluster-b",
                BgpMessage::Open {
                    asn: 64513,
                    router_id: IpAddr::V4(Ipv4Addr::new(192, 168, 2, 10)),
                    hold_time_secs: 90,
                    auth_token: Some("wrong-token".to_string()),
                },
            )
            .is_err()
        );

        // Correct OPEN + Keepalive reaches Established.
        assert_eq!(
            bgpd.handle_message(
                "cluster-b",
                BgpMessage::Open {
                    asn: 64513,
                    router_id: IpAddr::V4(Ipv4Addr::new(192, 168, 2, 10)),
                    hold_time_secs: 90,
                    auth_token: Some("secret-token".to_string()),
                },
            )
            .unwrap(),
            BgpState::OpenConfirm
        );
        assert_eq!(
            bgpd.handle_message("cluster-b", BgpMessage::Keepalive)
                .unwrap(),
            BgpState::Established
        );

        // Valid remote Pod CIDR accepted.
        bgpd.handle_message(
            "cluster-b",
            BgpMessage::Update(BgpUpdate {
                advertised: vec!["10.20.0.0/16".parse().unwrap()],
                ..Default::default()
            }),
        )
        .unwrap();
        assert_eq!(bgpd.rib.loc_rib().len(), 1);

        // Overlapping local CIDR rejected.
        assert!(
            bgpd.handle_message(
                "cluster-b",
                BgpMessage::Update(BgpUpdate {
                    advertised: vec!["10.10.1.0/24".parse().unwrap()],
                    ..Default::default()
                }),
            )
            .is_err()
        );

        // Unauthorized prefix rejected.
        assert!(
            bgpd.handle_message(
                "cluster-b",
                BgpMessage::Update(BgpUpdate {
                    advertised: vec!["10.99.0.0/16".parse().unwrap()],
                    ..Default::default()
                }),
            )
            .is_err()
        );

        // Withdraw removes route cleanly.
        bgpd.handle_message(
            "cluster-b",
            BgpMessage::Update(BgpUpdate {
                withdrawn: vec!["10.20.0.0/16".parse().unwrap()],
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(bgpd.rib.loc_rib().is_empty());

        // Rejects programming routes onto non-Orchestra interfaces.
        assert!(
            provider_adapters::linux::routes::replace_orchestra_route(
                "10.20.0.0/16".parse().unwrap(),
                "cilium_host",
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn test_mesh_bpf_pin_hierarchy_and_firewall_isolation() {
        use crate::data_plane::firewall::{ORCHESTRA_NFT_TABLE, render_mesh_nftables_rules};
        use crate::data_plane::pins::{
            link_pin_path, map_pin_path, program_pin_path, validate_mesh_pin_path,
        };

        assert_eq!(
            program_pin_path("orchestra_mesh_tc_orch-wg0")
                .unwrap()
                .to_str(),
            Some("/sys/fs/bpf/orchestra/mesh/programs/orchestra_mesh_tc_orch-wg0")
        );
        assert_eq!(
            map_pin_path("orchestra_mesh_tunnels").unwrap().to_str(),
            Some("/sys/fs/bpf/orchestra/mesh/maps/orchestra_mesh_tunnels")
        );
        assert_eq!(
            link_pin_path("orchestra_mesh_link_0").unwrap().to_str(),
            Some("/sys/fs/bpf/orchestra/mesh/links/orchestra_mesh_link_0")
        );

        assert!(validate_mesh_pin_path("/sys/fs/bpf/cilium/maps/cilium_ct4").is_err());
        assert!(validate_mesh_pin_path("/sys/fs/bpf/calico/dp").is_err());
        assert!(program_pin_path("../cilium/prog").is_err());

        let nft = render_mesh_nftables_rules("orch-wg0").unwrap();
        assert!(nft.contains(&format!("table inet {ORCHESTRA_NFT_TABLE}")));
        assert!(nft.contains("orch-wg0"));
        assert!(render_mesh_nftables_rules("cilium_host").is_err());

        let mut dp = data_plane::MeshDataPlane::new();
        let pin = dp.attach_mesh_hook("orch-wg0").unwrap();
        assert!(pin.starts_with("/sys/fs/bpf/orchestra/mesh/programs/"));
    }

    #[test]
    fn test_default_deny_policy_and_mesh_fqdn_resolution() {
        use crate::policy::{MeshAccessPolicy, PolicyAction, PolicyManager};
        use crate::reconciliation::MeshReconciler;
        use crate::service_discovery::{MeshEndpoint, ServiceDiscovery};

        // Default policy is Deny.
        let mut policy = PolicyManager::default();
        assert_eq!(policy.default_action(), PolicyAction::Deny);
        assert!(
            policy
                .authorize(
                    "cluster-a",
                    "frontend",
                    "cluster-b",
                    "payments",
                    "payment-api"
                )
                .is_err()
        );

        // Explicit allow permits only when service is exported.
        policy.add_policy(MeshAccessPolicy {
            name: "allow-frontend-to-payments".to_string(),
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
                    false
                )
                .is_err()
        );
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

        // DNS parsing + local preference + failover.
        assert_eq!(
            ServiceDiscovery::parse_mesh_fqdn("payment-api.payments.mesh.local"),
            Some(("payments", "payment-api"))
        );
        assert_eq!(ServiceDiscovery::parse_mesh_fqdn("bad.example.com"), None);

        let mut sd = ServiceDiscovery::new();
        sd.export_service(
            "cluster-a",
            "payments",
            "payment-api",
            vec![MeshEndpoint {
                cluster_name: "cluster-a".to_string(),
                ip: IpAddr::V4(Ipv4Addr::new(10, 10, 1, 20)),
                port: 8443,
                protocol: "TCP".to_string(),
                healthy: true,
                weight: 100,
            }],
        );
        sd.export_service(
            "cluster-b",
            "payments",
            "payment-api",
            vec![MeshEndpoint {
                cluster_name: "cluster-b".to_string(),
                ip: IpAddr::V4(Ipv4Addr::new(10, 20, 1, 20)),
                port: 8443,
                protocol: "TCP".to_string(),
                healthy: true,
                weight: 100,
            }],
        );
        assert!(sd.is_exported("payments", "payment-api"));
        sd.import_service("cluster-a", "payments", "payment-api")
            .unwrap();
        assert!(sd.is_imported_by("cluster-a", "payments", "payment-api"));

        let mut health = health::HealthManager::new();
        health.record_cluster_health("cluster-a", HealthState::Healthy, 1);
        health.record_cluster_health("cluster-b", HealthState::Healthy, 10);

        let resolved = sd
            .resolve_fqdn("payment-api.payments.mesh.local", "cluster-a", &health)
            .unwrap();
        assert_eq!(resolved.cluster_name, "cluster-a");

        health.record_cluster_health("cluster-a", HealthState::Unhealthy, 0);
        let failover = sd
            .resolve_fqdn("payment-api.payments.mesh.local", "cluster-a", &health)
            .unwrap();
        assert_eq!(failover.cluster_name, "cluster-b");

        let mut reconciler = MeshReconciler::new();
        let report = reconciler.reconcile_once(2, 1, 2, vec!["cluster-a".to_string()]);
        assert_eq!(report.clusters_reconciled, 2);
        assert_eq!(report.unhealthy_clusters, vec!["cluster-a"]);
        assert!(reconciler.last_report().is_some());
    }
}
