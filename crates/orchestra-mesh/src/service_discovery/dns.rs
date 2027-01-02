//! Minimal RFC 1035 UDP DNS responder for `<service>.<namespace>.mesh.local`.
//!
//! Resolves `A` queries using `ServiceDiscovery::resolve_fqdn` with local-cluster
//! preference and health-aware failover, with zero external DNS dependencies.

use super::ServiceDiscovery;
use crate::health::HealthManager;
use std::net::IpAddr;

const DNS_HEADER_LEN: usize = 12;
const QTYPE_A: u16 = 1;
const QTYPE_AAAA: u16 = 28;
const QCLASS_IN: u16 = 1;
const RCODE_NOERROR: u8 = 0;
const RCODE_NXDOMAIN: u8 = 3;

/// Parsed DNS question (single-question packet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsQuery {
    pub tx_id: u16,
    pub qname: String,
    pub qtype: u16,
    pub qclass: u16,
    pub question_end: usize,
}

/// Parses a single-question RFC 1035 DNS query packet.
pub fn parse_dns_query(packet: &[u8]) -> Option<DnsQuery> {
    if packet.len() < DNS_HEADER_LEN + 5 {
        return None;
    }
    let tx_id = u16::from_be_bytes([packet[0], packet[1]]);
    let qdcount = u16::from_be_bytes([packet[4], packet[5]]);
    if qdcount == 0 {
        return None;
    }

    let mut idx = DNS_HEADER_LEN;
    let mut labels = Vec::new();
    loop {
        let len = *packet.get(idx)? as usize;
        idx += 1;
        if len == 0 {
            break;
        }
        // Reject compression pointers in questions.
        if len >= 64 || idx + len > packet.len() {
            return None;
        }
        let label = std::str::from_utf8(&packet[idx..idx + len]).ok()?;
        labels.push(label.to_ascii_lowercase());
        idx += len;
    }
    if idx + 4 > packet.len() {
        return None;
    }
    let qtype = u16::from_be_bytes([packet[idx], packet[idx + 1]]);
    let qclass = u16::from_be_bytes([packet[idx + 2], packet[idx + 3]]);
    Some(DnsQuery {
        tx_id,
        qname: labels.join("."),
        qtype,
        qclass,
        question_end: idx + 4,
    })
}

/// Returns true if `qname` belongs strictly to the `mesh.local` DNS zone.
pub fn is_mesh_local_domain(qname: &str) -> bool {
    let normalized = qname.trim_end_matches('.').to_ascii_lowercase();
    normalized.ends_with(".mesh.local")
}

/// Parses IPv4/IPv6 `nameserver` entries from `/etc/resolv.conf` contents.
pub fn parse_resolv_conf_nameservers(contents: &str) -> Vec<IpAddr> {
    contents
        .lines()
        .filter_map(|line| {
            let line = line.split('#').next().unwrap_or("").trim();
            let mut parts = line.split_whitespace();
            if parts.next() != Some("nameserver") {
                return None;
            }
            parts.next()?.parse::<IpAddr>().ok()
        })
        .collect()
}

/// Renders a CoreDNS stub-domain server block that forwards only `trust_domain`
/// (e.g. `mesh.local`) to `mesh_dns_addr` (e.g. `127.0.0.1:5353` or a Service IP:port)
/// without hijacking `cluster.local` or looping back through `/etc/resolv.conf`.
pub fn render_coredns_stub_block(trust_domain: &str, mesh_dns_addr: &str) -> String {
    let zone = trust_domain.trim().trim_end_matches('.');
    format!(
        "{zone}:53 {{\n\
         \terrors\n\
         \tcache 30\n\
         \tforward . {mesh_dns_addr}\n\
         }}\n"
    )
}

/// Builds a DNS response for `query` against `discovery` and `health`.
///
/// Returns `None` for queries outside `.mesh.local` so local `cluster.local`
/// DNS resolution is never hijacked.
pub fn build_dns_response(
    packet: &[u8],
    discovery: &ServiceDiscovery,
    local_cluster: &str,
    health: &HealthManager,
    ttl_secs: u32,
) -> Option<Vec<u8>> {
    let query = parse_dns_query(packet)?;
    if !is_mesh_local_domain(&query.qname) {
        return None;
    }
    let answer_ip: Option<IpAddr> = if query.qclass == QCLASS_IN {
        match query.qtype {
            QTYPE_A => discovery
                .resolve_fqdn(&query.qname, local_cluster, health)
                .filter(|ep| matches!(ep.ip, IpAddr::V4(_)))
                .map(|ep| ep.ip),
            QTYPE_AAAA => discovery
                .resolve_fqdn(&query.qname, local_cluster, health)
                .filter(|ep| matches!(ep.ip, IpAddr::V6(_)))
                .map(|ep| ep.ip),
            _ => None,
        }
    } else {
        None
    };

    let (rcode, ancount): (u8, u16) = if answer_ip.is_some() {
        (RCODE_NOERROR, 1)
    } else {
        (RCODE_NXDOMAIN, 0)
    };

    let mut resp = Vec::with_capacity(query.question_end + 28);
    resp.extend_from_slice(&query.tx_id.to_be_bytes());
    // Flags: QR=1, AA=1, RD copied from query, RCODE
    let rd = packet[2] & 0x01;
    resp.push(0x84 | rd);
    resp.push(rcode);
    resp.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    resp.extend_from_slice(&ancount.to_be_bytes()); // ANCOUNT
    resp.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
    resp.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT
    resp.extend_from_slice(&packet[DNS_HEADER_LEN..query.question_end]);

    if let Some(ip) = answer_ip {
        // Name pointer to question at offset 12 (0xC00C)
        resp.extend_from_slice(&[0xC0, 0x0C]);
        match ip {
            IpAddr::V4(v4) => {
                resp.extend_from_slice(&QTYPE_A.to_be_bytes());
                resp.extend_from_slice(&QCLASS_IN.to_be_bytes());
                resp.extend_from_slice(&ttl_secs.to_be_bytes());
                resp.extend_from_slice(&4u16.to_be_bytes());
                resp.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                resp.extend_from_slice(&QTYPE_AAAA.to_be_bytes());
                resp.extend_from_slice(&QCLASS_IN.to_be_bytes());
                resp.extend_from_slice(&ttl_secs.to_be_bytes());
                resp.extend_from_slice(&16u16.to_be_bytes());
                resp.extend_from_slice(&v6.octets());
            }
        }
    }

    Some(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_mesh_local_domain_rejects_cluster_local() {
        assert!(is_mesh_local_domain("checkout.payments.mesh.local"));
        assert!(is_mesh_local_domain("API.PROD.MESH.LOCAL."));
        assert!(!is_mesh_local_domain(
            "kubernetes.default.svc.cluster.local"
        ));
        assert!(!is_mesh_local_domain("example.com"));
    }

    #[test]
    fn test_parse_resolv_conf_and_coredns_stub_block() {
        let sample = "\
# generated by systemd-resolved
nameserver 8.8.8.8
nameserver 1.1.1.1 # secondary
search svc.cluster.local cluster.local
";
        let ns = parse_resolv_conf_nameservers(sample);
        assert_eq!(
            ns,
            vec![
                IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
                IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
            ]
        );

        let block = render_coredns_stub_block("mesh.local.", "10.96.0.53:5353");
        assert!(block.contains("mesh.local:53 {"));
        assert!(block.contains("forward . 10.96.0.53:5353"));
        assert!(!block.contains("cluster.local"));
    }
    use crate::health::HealthState;
    use crate::service_discovery::MeshEndpoint;
    use std::net::Ipv4Addr;

    fn encode_a_query(tx_id: u16, fqdn: &str) -> Vec<u8> {
        let mut pkt = Vec::new();
        pkt.extend_from_slice(&tx_id.to_be_bytes());
        pkt.extend_from_slice(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
        for label in fqdn.split('.') {
            pkt.push(label.len() as u8);
            pkt.extend_from_slice(label.as_bytes());
        }
        pkt.push(0);
        pkt.extend_from_slice(&QTYPE_A.to_be_bytes());
        pkt.extend_from_slice(&QCLASS_IN.to_be_bytes());
        pkt
    }

    #[test]
    fn test_mesh_local_dns_resolution_and_failover() {
        let mut discovery = ServiceDiscovery::new();
        let mut health = HealthManager::new();
        health.record_cluster_health("cluster-a", HealthState::Healthy, 5);
        health.record_cluster_health("cluster-b", HealthState::Healthy, 8);

        discovery.export_service(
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
        );
        discovery.export_service(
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
        );

        let pkt = encode_a_query(0x1234, "checkout.payments.mesh.local");
        let resp = build_dns_response(&pkt, &discovery, "cluster-a", &health, 30).unwrap();
        assert_eq!(u16::from_be_bytes([resp[0], resp[1]]), 0x1234);
        assert_eq!(resp[3] & 0x0F, RCODE_NOERROR);
        assert_eq!(u16::from_be_bytes([resp[6], resp[7]]), 1);
        assert_eq!(&resp[resp.len() - 4..], &[10, 244, 1, 10]);

        // Unhealthy local cluster fails over to cluster-b.
        health.record_cluster_health("cluster-a", HealthState::Unhealthy, 0);
        let failover = build_dns_response(&pkt, &discovery, "cluster-a", &health, 30).unwrap();
        assert_eq!(&failover[failover.len() - 4..], &[10, 245, 2, 20]);

        // Unknown service returns NXDOMAIN.
        let miss_pkt = encode_a_query(0x5678, "missing.payments.mesh.local");
        let miss = build_dns_response(&miss_pkt, &discovery, "cluster-a", &health, 30).unwrap();
        assert_eq!(miss[3] & 0x0F, RCODE_NXDOMAIN);
        assert_eq!(u16::from_be_bytes([miss[6], miss[7]]), 0);
    }

    #[test]
    fn test_mesh_local_dns_aaaa_ipv6_resolution() {
        let mut discovery = ServiceDiscovery::new();
        let mut health = HealthManager::new();
        health.record_cluster_health("cluster-v6", HealthState::Healthy, 4);
        let ipv6: std::net::Ipv6Addr = "fd00:10:24::10".parse().unwrap();
        discovery.export_service(
            "cluster-v6",
            "payments",
            "ledger",
            vec![MeshEndpoint {
                cluster_name: "cluster-v6".to_string(),
                ip: IpAddr::V6(ipv6),
                port: 8443,
                protocol: "TCP".to_string(),
                healthy: true,
                weight: 100,
            }],
        );

        let mut pkt = Vec::new();
        pkt.extend_from_slice(&0xABCDu16.to_be_bytes());
        pkt.extend_from_slice(&[0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
        for label in "ledger.payments.mesh.local".split('.') {
            pkt.push(label.len() as u8);
            pkt.extend_from_slice(label.as_bytes());
        }
        pkt.push(0);
        pkt.extend_from_slice(&QTYPE_AAAA.to_be_bytes());
        pkt.extend_from_slice(&QCLASS_IN.to_be_bytes());

        let resp = build_dns_response(&pkt, &discovery, "cluster-v6", &health, 30).unwrap();
        assert_eq!(resp[3] & 0x0F, RCODE_NOERROR);
        assert_eq!(u16::from_be_bytes([resp[6], resp[7]]), 1);
        assert_eq!(&resp[resp.len() - 16..], &ipv6.octets());
    }
}
