//! Async TCP session transport for Orchestra Mesh's native `bgpd`.
//!
//! Exchanges RFC 4271-framed `BgpMessage` values (`OPEN`, `KEEPALIVE`,
//! `UPDATE`, `NOTIFICATION`) over TCP and drives `BgpDaemon::handle_message`.

use super::BgpDaemon;
use super::fsm::BgpEvent;
use super::messages::{BGP_HEADER_LEN, BgpMessage, decode_header, decode_payload, encode_frame};
use crate::error::MeshError;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::RwLock;

/// Reads a single RFC 4271-framed `BgpMessage` from `stream`.
pub async fn read_bgp_message(stream: &mut TcpStream) -> Result<Option<BgpMessage>, MeshError> {
    let mut header = [0u8; BGP_HEADER_LEN];
    match stream.read_exact(&mut header).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(MeshError::BgpError(format!("BGP read header failed: {e}"))),
    }
    let (msg_type, payload_len) = decode_header(&header)?;
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        stream
            .read_exact(&mut payload)
            .await
            .map_err(|e| MeshError::BgpError(format!("BGP read payload failed: {e}")))?;
    }
    decode_payload(msg_type, &payload).map(Some)
}

/// Writes a single RFC 4271-framed `BgpMessage` to `stream`.
pub async fn write_bgp_message(
    stream: &mut TcpStream,
    msg: &BgpMessage,
) -> Result<(), MeshError> {
    let frame = encode_frame(msg)?;
    stream
        .write_all(&frame)
        .await
        .map_err(|e| MeshError::BgpError(format!("BGP write failed: {e}")))?;
    stream
        .flush()
        .await
        .map_err(|e| MeshError::BgpError(format!("BGP flush failed: {e}")))?;
    Ok(())
}

/// Handles an accepted inbound BGP TCP connection against a shared `BgpDaemon`.
///
/// The peer is matched by remote IP address (or falls back to answering with a
/// `KEEPALIVE` header for unknown probe connections without mutating the RIB).
pub async fn serve_inbound_peer(
    mut stream: TcpStream,
    peer_addr: SocketAddr,
    daemon: Arc<RwLock<BgpDaemon>>,
) -> Result<(), MeshError> {
    while let Some(msg) = read_bgp_message(&mut stream).await? {
        let matched_peer = {
            let d = daemon.read().await;
            d.peers
                .iter()
                .find(|(_, p)| p.address == peer_addr.ip())
                .map(|(name, _)| name.clone())
        };

        let Some(peer_name) = matched_peer else {
            // Probe or unconfigured peer: reply with Keepalive header without mutating RIB.
            if matches!(msg, BgpMessage::Keepalive | BgpMessage::Open { .. }) {
                write_bgp_message(&mut stream, &BgpMessage::Keepalive).await?;
            }
            continue;
        };

        let reply = {
            let mut d = daemon.write().await;
            let _ = d.apply_event(&peer_name, BgpEvent::Start);
            let _ = d.apply_event(&peer_name, BgpEvent::TcpConnected);
            match d.handle_message(&peer_name, msg.clone()) {
                Ok(_) => match msg {
                    BgpMessage::Open { .. } | BgpMessage::Keepalive => Some(BgpMessage::Keepalive),
                    BgpMessage::Notification { .. } => None,
                    BgpMessage::Update(_) => Some(BgpMessage::Keepalive),
                },
                Err(e) => Some(BgpMessage::Notification {
                    code: 2,
                    subcode: 0,
                    reason: e.to_string(),
                }),
            }
        };

        if let Some(resp) = reply {
            let is_notify = matches!(resp, BgpMessage::Notification { .. });
            write_bgp_message(&mut stream, &resp).await?;
            if is_notify {
                break;
            }
        } else {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::bgpd::messages::BgpUpdate;
    use ipnet::Ipv4Net;
    use std::net::{IpAddr, Ipv4Addr};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn test_bgpd_tcp_open_keepalive_update_and_withdraw() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let daemon = Arc::new(RwLock::new(BgpDaemon::new(
            64512,
            IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
        )));
        let allowed: Ipv4Net = "10.36.0.0/16".parse().unwrap();
        daemon.write().await.add_peer(
            "cluster-b",
            64513,
            IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
            "orch-net0",
            Some("secret-token".to_string()),
            vec![allowed],
        );

        let srv_daemon = daemon.clone();
        let server = tokio::spawn(async move {
            let (sock, peer_addr) = listener.accept().await.unwrap();
            let _ = serve_inbound_peer(sock, peer_addr, srv_daemon).await;
        });

        let mut client = TcpStream::connect(addr).await.unwrap();

        // 1. OPEN with valid ASN & token
        write_bgp_message(
            &mut client,
            &BgpMessage::Open {
                asn: 64513,
                router_id: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)),
                hold_time_secs: 90,
                auth_token: Some("secret-token".to_string()),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            read_bgp_message(&mut client).await.unwrap(),
            Some(BgpMessage::Keepalive)
        );

        // 2. KEEPALIVE transitions OpenConfirm -> Established
        write_bgp_message(&mut client, &BgpMessage::Keepalive)
            .await
            .unwrap();
        assert_eq!(
            read_bgp_message(&mut client).await.unwrap(),
            Some(BgpMessage::Keepalive)
        );

        // 3. UPDATE advertises authorized prefix
        write_bgp_message(
            &mut client,
            &BgpMessage::Update(BgpUpdate {
                advertised: vec![allowed],
                withdrawn: vec![],
                next_hop: Some(IpAddr::V4(Ipv4Addr::new(10, 200, 0, 2))),
                as_path: vec![64513],
                tunnel_interface: Some("orch-net0".to_string()),
            }),
        )
        .await
        .unwrap();
        assert_eq!(
            read_bgp_message(&mut client).await.unwrap(),
            Some(BgpMessage::Keepalive)
        );
        assert_eq!(daemon.read().await.rib.loc_rib().len(), 1);

        // 4. UPDATE withdraws prefix
        write_bgp_message(
            &mut client,
            &BgpMessage::Update(BgpUpdate {
                advertised: vec![],
                withdrawn: vec![allowed],
                next_hop: None,
                as_path: vec![],
                tunnel_interface: None,
            }),
        )
        .await
        .unwrap();
        assert_eq!(
            read_bgp_message(&mut client).await.unwrap(),
            Some(BgpMessage::Keepalive)
        );
        assert_eq!(daemon.read().await.rib.loc_rib().len(), 0);

        drop(client);
        let _ = server.await;
    }
}
