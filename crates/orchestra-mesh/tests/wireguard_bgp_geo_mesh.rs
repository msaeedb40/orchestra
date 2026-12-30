//! Integration tests verifying:
//! 1. WireGuard tunnel TX/RX packet send & receive telemetry and handshake health.
//! 2. All BGP sessions reach `Established` and stay running with populated Loc-RIB routes.
//! 3. Bidirectional packet send/receive across clusters in different geographical regions
//!    and heterogeneous CNI providers (Cilium & Calico).

use orchestra_core::network::CniPlugin;
use orchestra_mesh::MeshControlPlane;
use orchestra_mesh::health::HealthState;
use orchestra_mesh::policy::{MeshAccessPolicy, PolicyAction};
use orchestra_mesh::routing::bgpd::fsm::BgpState;
use orchestra_mesh::service_discovery::MeshEndpoint;
use orchestra_mesh::service_discovery::dns::build_dns_response;
use orchestra_mesh::tunnel::TunnelState;
use orchestra_mesh::tunnel::wireguard::{
    compute_tunnel_mtu, parse_wg_dump, validate_no_endpoint_recursion,
};
use std::net::{IpAddr, Ipv4Addr};

struct GeoCluster<'a> {
    name: &'a str,
    region: &'a str,
    cni: CniPlugin,
    pod_cidr: &'a str,
    service_cidr: &'a str,
    gateway_ip: Ipv4Addr,
    sample_pod_ip: Ipv4Addr,
    wg_pubkey: &'a str,
    rtt_ms: u32,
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
fn test_wireguard_tx_rx_all_bgp_established_and_geo_mesh() {
    let clusters = [
        GeoCluster {
            name: "cluster-us-east",
            region: "us-east-1",
            cni: CniPlugin::Cilium,
            pod_cidr: "10.10.0.0/16",
            service_cidr: "10.96.0.0/16",
            gateway_ip: Ipv4Addr::new(198, 51, 100, 10),
            sample_pod_ip: Ipv4Addr::new(10, 10, 1, 10),
            wg_pubkey: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            rtt_ms: 12,
        },
        GeoCluster {
            name: "cluster-eu-west",
            region: "eu-west-1",
            cni: CniPlugin::Calico,
            pod_cidr: "10.20.0.0/16",
            service_cidr: "10.97.0.0/16",
            gateway_ip: Ipv4Addr::new(203, 0, 113, 20),
            sample_pod_ip: Ipv4Addr::new(10, 20, 2, 20),
            wg_pubkey: "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=",
            rtt_ms: 85,
        },
        GeoCluster {
            name: "cluster-ap-south",
            region: "ap-south-1",
            cni: CniPlugin::Cilium,
            pod_cidr: "10.30.0.0/16",
            service_cidr: "10.98.0.0/16",
            gateway_ip: Ipv4Addr::new(192, 0, 2, 30),
            sample_pod_ip: Ipv4Addr::new(10, 30, 3, 30),
            wg_pubkey: "CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=",
            rtt_ms: 160,
        },
        GeoCluster {
            name: "cluster-me-central",
            region: "me-central-1",
            cni: CniPlugin::Calico,
            pod_cidr: "10.40.0.0/16",
            service_cidr: "10.99.0.0/16",
            gateway_ip: Ipv4Addr::new(198, 51, 100, 40),
            sample_pod_ip: Ipv4Addr::new(10, 40, 4, 40),
            wg_pubkey: "DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD=",
            rtt_ms: 115,
        },
    ];

    let mut mesh = MeshControlPlane::new();
    mesh.tunnel_interface = "orch-net0".to_string();
    mesh.enable();
    mesh.init().unwrap();

    // Join all 4 geographically distributed clusters.
    for c in &clusters {
        mesh.join_cluster(
            c.name,
            c.cni,
            c.pod_cidr.parse().unwrap(),
            c.service_cidr.parse().unwrap(),
            IpAddr::V4(c.gateway_ip),
            51820,
        )
        .unwrap();
        // Verify MTU and no underlay recursion for each cluster's gateway.
        assert_eq!(compute_tunnel_mtu(1500, false).unwrap(), 1440);
        validate_no_endpoint_recursion(IpAddr::V4(c.gateway_ip), &[c.pod_cidr.to_string()])
            .unwrap();
    }

    // 1. Verify ALL BGP sessions are Established and running with distinct ASNs.
    let bgp_snap = mesh.dataplane.routing.bgpd.status_snapshot(true, 1790);
    assert!(bgp_snap.peer_count >= 3, "expected BGP peers registered");
    assert_eq!(
        bgp_snap.established_sessions, bgp_snap.peer_count,
        "all BGP sessions must be Established"
    );
    let mut seen_asns = std::collections::HashSet::new();
    for peer in &bgp_snap.peers {
        assert_eq!(
            peer.state,
            BgpState::Established,
            "peer '{}' in region mesh not Established",
            peer.cluster_name
        );
        assert!(
            seen_asns.insert(peer.asn),
            "duplicate ASN {} on peer '{}'",
            peer.asn,
            peer.cluster_name
        );
    }

    // 2. Simulate real WireGuard `wg dump` packet send/receive telemetry across all regions.
    let now_epoch: u64 = 1_700_000_000;
    let mut dump_lines = vec!["private\tpublic\t51820\toff".to_string()];
    for (idx, c) in clusters.iter().enumerate() {
        let tx_bytes = ((idx + 1) as u64) * 4096;
        let rx_bytes = ((idx + 1) as u64) * 8192;
        let last_hs = now_epoch - 15; // fresh handshake (15s ago)
        dump_lines.push(format!(
            "{}\t(none)\t{}:51820\t{}\t{}\t{}\t{}\t25",
            c.wg_pubkey, c.gateway_ip, c.pod_cidr, last_hs, rx_bytes, tx_bytes
        ));
    }
    let parsed_stats = parse_wg_dump(&dump_lines.join("\n"));
    assert_eq!(parsed_stats.len(), clusters.len());

    // Bind peer pubkeys on established tunnels and verify TX/RX packet counters propagate.
    let local_cluster = clusters[0].name;
    for c in &clusters[1..] {
        let mut t =
            mesh.tunnels
                .establish_tunnel(local_cluster, c.name, IpAddr::V4(c.gateway_ip), 51820);
        t.peer_public_key = Some(c.wg_pubkey.to_string());
        // Apply live stats for each remote region tunnel.
        let stats = parsed_stats
            .iter()
            .find(|s| s.public_key == c.wg_pubkey)
            .unwrap();
        assert!(stats.rx_bytes > 0 && stats.tx_bytes > 0);
        assert!(stats.handshake_age_secs(now_epoch).unwrap() <= 180);

        mesh.connectivity.update_tunnel_stats(
            local_cluster,
            c.name,
            stats.rx_bytes,
            stats.tx_bytes,
            stats.handshake_age_secs(now_epoch),
        );
        let hs_state = mesh.health.record_wireguard_handshake(
            c.name,
            stats.handshake_age_secs(now_epoch),
            c.rtt_ms,
        );
        assert_eq!(hs_state, HealthState::Healthy);

        // Verify simulated packet receipt updated link status to connected with non-zero bytes.
        let link = mesh
            .connectivity
            .list()
            .into_iter()
            .find(|l| l.source_cluster == local_cluster && l.target_cluster == c.name)
            .unwrap();
        assert!(
            link.connected,
            "link to {} ({}) must be connected",
            c.name, c.region
        );
        assert_eq!(link.rx_bytes, stats.rx_bytes);
        assert_eq!(link.tx_bytes, stats.tx_bytes);
    }
    mesh.health
        .record_cluster_health(local_cluster, HealthState::Healthy, clusters[0].rtt_ms);

    // Also verify TunnelManager marks tunnel Up on fresh handshake via apply_peer_telemetry.
    let tunnel = mesh
        .tunnels
        .list()
        .into_iter()
        .next()
        .expect("expected active tunnel");
    assert_eq!(tunnel.state, TunnelState::Up);

    // 3. Verify bidirectional packet path & policy across EVERY pair of geographical regions.
    mesh.policy.add_policy(MeshAccessPolicy {
        name: "allow-geo-echo".to_string(),
        source_cluster: Some("*".to_string()),
        source_namespace: "geo-test".to_string(),
        target_cluster: Some("*".to_string()),
        target_namespace: "geo-test".to_string(),
        target_service: Some("echo".to_string()),
        action: PolicyAction::Allow,
    });

    for (i, src) in clusters.iter().enumerate() {
        mesh.export_service(
            src.name,
            "geo-test",
            "echo",
            vec![MeshEndpoint {
                cluster_name: src.name.to_string(),
                ip: IpAddr::V4(src.sample_pod_ip),
                port: 8080,
                protocol: "TCP".to_string(),
                healthy: true,
                weight: 100,
            }],
        )
        .unwrap();

        for dst in &clusters[i + 1..] {
            let path = mesh.dataplane.forwarding.verify_bidirectional_path(
                &mesh.dataplane.routing,
                src.name,
                src.sample_pod_ip,
                dst.name,
                dst.sample_pod_ip,
            );
            assert!(
                path.symmetric,
                "asymmetric path between {} ({}) and {} ({}): {}",
                src.name, src.region, dst.name, dst.region, path.reason
            );
            assert!(
                mesh.policy
                    .authorize(src.name, "geo-test", dst.name, "geo-test", "echo")
                    .is_ok()
            );
        }
    }

    // 4. Verify geo DNS resolves locally first and fails over to a healthy remote region.
    let query = encode_a_query(0x4242, "echo.geo-test.mesh.local");
    let local_resp =
        build_dns_response(&query, &mesh.discovery, "cluster-us-east", &mesh.health, 30).unwrap();
    assert_eq!(&local_resp[local_resp.len() - 4..], &[10, 10, 1, 10]);

    // Simulate US-East outage -> DNS fails over to another healthy geo region.
    mesh.health
        .record_cluster_health("cluster-us-east", HealthState::Unhealthy, 0);
    let failover_resp =
        build_dns_response(&query, &mesh.discovery, "cluster-us-east", &mesh.health, 30).unwrap();
    let failover_ip = &failover_resp[failover_resp.len() - 4..];
    assert_ne!(failover_ip, &[10, 10, 1, 10]);
    assert!(
        failover_ip == [10, 20, 2, 20]
            || failover_ip == [10, 30, 3, 30]
            || failover_ip == [10, 40, 4, 40],
        "unexpected failover IP: {failover_ip:?}"
    );
}

#[test]
fn test_wireguard_lan_and_internet_udp_send_receive() {
    use std::net::UdpSocket;
    use std::time::Duration;

    // LAN (RFC 1918) vs Internet (public/WAN) underlay profile checks.
    let lan_ep = IpAddr::V4(Ipv4Addr::new(172, 24, 0, 10));
    let wan_ep = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 20));
    match (lan_ep, wan_ep) {
        (IpAddr::V4(l), IpAddr::V4(w)) => {
            assert!(l.is_private(), "LAN endpoint must be RFC 1918 private");
            assert!(
                !w.is_private(),
                "Internet endpoint must be public/non-RFC1918"
            );
        }
        _ => unreachable!(),
    }

    // LAN MTU (1500 IPv4 -> 1440) and Internet MTU (1500 IPv6 -> 1420, 1492 PPPoE -> 1432).
    assert_eq!(compute_tunnel_mtu(1500, false).unwrap(), 1440);
    assert_eq!(compute_tunnel_mtu(1500, true).unwrap(), 1420);
    assert_eq!(compute_tunnel_mtu(1492, false).unwrap(), 1432);

    // Ensure neither LAN nor Internet underlay endpoints recurse through allowed Pod CIDRs.
    validate_no_endpoint_recursion(lan_ep, &["10.20.0.0/16".to_string()]).unwrap();
    validate_no_endpoint_recursion(wan_ep, &["10.10.0.0/16".to_string()]).unwrap();

    // Real bidirectional UDP send/receive check between simulated LAN and Internet peers.
    let lan_sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    let wan_sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    lan_sock
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    wan_sock
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();

    let lan_addr = lan_sock.local_addr().unwrap();
    let wan_addr = wan_sock.local_addr().unwrap();

    let lan_payload = b"ORCH-WG-LAN-TO-INET-PACKET";
    let sent_to_wan = lan_sock.send_to(lan_payload, wan_addr).unwrap();
    assert_eq!(sent_to_wan, lan_payload.len());

    let mut recv_buf = [0u8; 64];
    let (n_wan, from_lan) = wan_sock.recv_from(&mut recv_buf).unwrap();
    assert_eq!(&recv_buf[..n_wan], lan_payload);
    assert_eq!(from_lan, lan_addr);

    let wan_payload = b"ORCH-WG-INET-TO-LAN-REPLY";
    let sent_to_lan = wan_sock.send_to(wan_payload, lan_addr).unwrap();
    assert_eq!(sent_to_lan, wan_payload.len());

    let (n_lan, from_wan) = lan_sock.recv_from(&mut recv_buf).unwrap();
    assert_eq!(&recv_buf[..n_lan], wan_payload);
    assert_eq!(from_wan, wan_addr);

    // Feed real transmitted/received byte counts into `wg dump` parser with NAT keepalive=25s.
    let now_epoch: u64 = 1_700_000_000;
    let dump = format!(
        "priv\tpub\t51820\toff\n\
         AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\t(none)\t172.24.0.10:51820\t10.10.0.0/16\t{}\t{}\t{}\t25\n\
         BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=\t(none)\t203.0.113.20:51820\t10.20.0.0/16\t{}\t{}\t{}\t25",
        now_epoch - 5,
        n_lan,
        sent_to_wan,
        now_epoch - 8,
        n_wan,
        sent_to_lan,
    );
    let parsed = parse_wg_dump(&dump);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].persistent_keepalive, Some(25));
    assert_eq!(parsed[0].rx_bytes, n_lan as u64);
    assert_eq!(parsed[0].tx_bytes, sent_to_wan as u64);
    assert_eq!(parsed[1].persistent_keepalive, Some(25));
    assert_eq!(parsed[1].rx_bytes, n_wan as u64);
    assert_eq!(parsed[1].tx_bytes, sent_to_lan as u64);
}

#[test]
fn test_wireguard_lan_and_internet_udp_send_receive() {
    use std::net::UdpSocket;
    use std::time::Duration;

    // LAN (RFC 1918) vs Internet (public/WAN) underlay profile checks.
    let lan_ep = IpAddr::V4(Ipv4Addr::new(172, 24, 0, 10));
    let wan_ep = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 20));
    match (lan_ep, wan_ep) {
        (IpAddr::V4(l), IpAddr::V4(w)) => {
            assert!(l.is_private(), "LAN endpoint must be RFC 1918 private");
            assert!(!w.is_private(), "Internet endpoint must be public/non-RFC1918");
        }
        _ => unreachable!(),
    }

    // LAN MTU (1500 IPv4 -> 1440) and Internet MTU (1500 IPv6 -> 1420, 1492 PPPoE -> 1432).
    assert_eq!(compute_tunnel_mtu(1500, false).unwrap(), 1440);
    assert_eq!(compute_tunnel_mtu(1500, true).unwrap(), 1420);
    assert_eq!(compute_tunnel_mtu(1492, false).unwrap(), 1432);

    // Ensure neither LAN nor Internet underlay endpoints recurse through allowed Pod CIDRs.
    validate_no_endpoint_recursion(lan_ep, &["10.20.0.0/16".to_string()]).unwrap();
    validate_no_endpoint_recursion(wan_ep, &["10.10.0.0/16".to_string()]).unwrap();

    // Real bidirectional UDP send/receive check between simulated LAN and Internet peers.
    let lan_sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    let wan_sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    lan_sock
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    wan_sock
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();

    let lan_addr = lan_sock.local_addr().unwrap();
    let wan_addr = wan_sock.local_addr().unwrap();

    let lan_payload = b"ORCH-WG-LAN-TO-INET-PACKET";
    let sent_to_wan = lan_sock.send_to(lan_payload, wan_addr).unwrap();
    assert_eq!(sent_to_wan, lan_payload.len());

    let mut recv_buf = [0u8; 64];
    let (n_wan, from_lan) = wan_sock.recv_from(&mut recv_buf).unwrap();
    assert_eq!(&recv_buf[..n_wan], lan_payload);
    assert_eq!(from_lan, lan_addr);

    let wan_payload = b"ORCH-WG-INET-TO-LAN-REPLY";
    let sent_to_lan = wan_sock.send_to(wan_payload, lan_addr).unwrap();
    assert_eq!(sent_to_lan, wan_payload.len());

    let (n_lan, from_wan) = lan_sock.recv_from(&mut recv_buf).unwrap();
    assert_eq!(&recv_buf[..n_lan], wan_payload);
    assert_eq!(from_wan, wan_addr);

    // Feed real transmitted/received byte counts into `wg dump` parser with NAT keepalive=25s.
    let now_epoch: u64 = 1_700_000_000;
    let dump = format!(
        "priv\tpub\t51820\toff\n\
         AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\t(none)\t172.24.0.10:51820\t10.10.0.0/16\t{}\t{}\t{}\t25\n\
         BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=\t(none)\t203.0.113.20:51820\t10.20.0.0/16\t{}\t{}\t{}\t25",
        now_epoch - 5,
        n_lan,
        sent_to_wan,
        now_epoch - 8,
        n_wan,
        sent_to_lan,
    );
    let parsed = parse_wg_dump(&dump);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].persistent_keepalive, Some(25));
    assert_eq!(parsed[0].rx_bytes, n_lan as u64);
    assert_eq!(parsed[0].tx_bytes, sent_to_wan as u64);
    assert_eq!(parsed[1].persistent_keepalive, Some(25));
    assert_eq!(parsed[1].rx_bytes, n_wan as u64);
    assert_eq!(parsed[1].tx_bytes, sent_to_lan as u64);
}
