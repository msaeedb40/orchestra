//! BGP protocol message models and RFC 4271 header framing.

use crate::error::MeshError;
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// RFC 4271 16-byte marker (all 0xFF).
pub const BGP_MARKER: [u8; 16] = [0xFF; 16];
/// RFC 4271 fixed header length (16-byte marker + 2-byte length + 1-byte type).
pub const BGP_HEADER_LEN: usize = 19;

/// BGP message type codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum BgpMessageType {
    Open = 1,
    Update = 2,
    Notification = 3,
    Keepalive = 4,
}

impl BgpMessageType {
    pub fn from_byte(b: u8) -> Result<Self, MeshError> {
        match b {
            1 => Ok(Self::Open),
            2 => Ok(Self::Update),
            3 => Ok(Self::Notification),
            4 => Ok(Self::Keepalive),
            _ => Err(MeshError::BgpError(format!("unknown BGP message type {b}"))),
        }
    }
}

/// Logical BGP messages exchanged between Orchestra Mesh peers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BgpMessage {
    Open {
        asn: u32,
        router_id: IpAddr,
        hold_time_secs: u16,
        auth_token: Option<String>,
    },
    Update(BgpUpdate),
    Keepalive,
    Notification {
        code: u8,
        subcode: u8,
        reason: String,
    },
}

/// Route advertisement and withdrawal payload.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BgpUpdate {
    pub advertised: Vec<Ipv4Net>,
    pub withdrawn: Vec<Ipv4Net>,
    pub next_hop: Option<IpAddr>,
    pub as_path: Vec<u32>,
    pub tunnel_interface: Option<String>,
}

/// Encodes a minimal RFC 4271 header for the given message type and payload length.
pub fn encode_header(
    msg_type: BgpMessageType,
    payload_len: usize,
) -> Result<[u8; BGP_HEADER_LEN], MeshError> {
    let total_len = BGP_HEADER_LEN
        .checked_add(payload_len)
        .ok_or_else(|| MeshError::BgpError("BGP message length overflow".to_string()))?;
    if total_len > 4096 {
        return Err(MeshError::BgpError(format!(
            "BGP message length {total_len} exceeds RFC 4271 max (4096)"
        )));
    }
    let mut header = [0u8; BGP_HEADER_LEN];
    header[..16].copy_from_slice(&BGP_MARKER);
    let len_bytes = (total_len as u16).to_be_bytes();
    header[16] = len_bytes[0];
    header[17] = len_bytes[1];
    header[18] = msg_type as u8;
    Ok(header)
}

/// Decodes and validates an RFC 4271 header, returning `(message_type, payload_len)`.
pub fn decode_header(header: &[u8]) -> Result<(BgpMessageType, usize), MeshError> {
    if header.len() < BGP_HEADER_LEN {
        return Err(MeshError::BgpError("truncated BGP header".to_string()));
    }
    if header[..16] != BGP_MARKER {
        return Err(MeshError::BgpError("invalid BGP marker".to_string()));
    }
    let total_len = u16::from_be_bytes([header[16], header[17]]) as usize;
    if !(BGP_HEADER_LEN..=4096).contains(&total_len) {
        return Err(MeshError::BgpError(format!(
            "invalid BGP message length {total_len}"
        )));
    }
    let msg_type = BgpMessageType::from_byte(header[18])?;
    Ok((msg_type, total_len - BGP_HEADER_LEN))
}

impl BgpMessage {
    pub fn message_type(&self) -> BgpMessageType {
        match self {
            Self::Open { .. } => BgpMessageType::Open,
            Self::Update(_) => BgpMessageType::Update,
            Self::Keepalive => BgpMessageType::Keepalive,
            Self::Notification { .. } => BgpMessageType::Notification,
        }
    }
}

/// Encodes a `BgpMessage` into an RFC 4271 framed buffer (19-byte header + payload).
/// `Keepalive` frames carry a zero-byte payload per RFC 4271.
pub fn encode_frame(msg: &BgpMessage) -> Result<Vec<u8>, MeshError> {
    let payload = match msg {
        BgpMessage::Keepalive => Vec::new(),
        _ => serde_json::to_vec(msg)
            .map_err(|e| MeshError::BgpError(format!("failed to encode BGP payload: {e}")))?,
    };
    let header = encode_header(msg.message_type(), payload.len())?;
    let mut frame = Vec::with_capacity(BGP_HEADER_LEN + payload.len());
    frame.extend_from_slice(&header);
    frame.extend_from_slice(&payload);
    Ok(frame)
}

/// Decodes a `BgpMessage` from an RFC 4271 message type and payload slice.
pub fn decode_payload(msg_type: BgpMessageType, payload: &[u8]) -> Result<BgpMessage, MeshError> {
    match msg_type {
        BgpMessageType::Keepalive => Ok(BgpMessage::Keepalive),
        _ => serde_json::from_slice(payload)
            .map_err(|e| MeshError::BgpError(format!("failed to decode BGP payload: {e}"))),
    }
}
