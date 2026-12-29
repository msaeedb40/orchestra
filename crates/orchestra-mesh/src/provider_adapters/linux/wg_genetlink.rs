//! Native Linux Generic Netlink (`NETLINK_GENERIC`) framing for WireGuard (`wireguard` family).
//!
//! Zero external crate dependencies — uses the stable Linux `genl_family` /
//! `wgdevice_attribute` / `wgpeer_attribute` kernel ABI (`<linux/wireguard.h>`).
//!
//! Strictly guarded so operations only target Orchestra-owned `orch-*` interfaces.

use crate::error::MeshError;
use crate::provider_adapters::linux::interfaces::is_orchestra_mesh_interface;
use crate::provider_adapters::linux::netlink::NLMSG_HDRLEN;

pub const NETLINK_GENERIC: i32 = 16;
pub const GENL_ID_CTRL: u16 = 0x10;
pub const GENL_HDRLEN: usize = 4;

pub const CTRL_CMD_GETFAMILY: u8 = 3;
pub const CTRL_ATTR_FAMILY_ID: u16 = 1;
pub const CTRL_ATTR_FAMILY_NAME: u16 = 2;

pub const WG_GENL_NAME: &str = "wireguard";
pub const WG_GENL_VERSION: u8 = 1;

pub const WG_CMD_GET_DEVICE: u8 = 0;
pub const WG_CMD_SET_DEVICE: u8 = 1;

pub const WGDEVICE_A_IFNAME: u16 = 2;
pub const WGDEVICE_A_PRIVATE_KEY: u16 = 3;
pub const WGDEVICE_A_LISTEN_PORT: u16 = 5;

pub const NLM_F_REQUEST: u16 = 0x0001;
pub const NLM_F_ACK: u16 = 0x0004;
pub const NLM_F_DUMP: u16 = 0x0300;
pub const NLA_ALIGNTO: usize = 4;

fn nla_align(len: usize) -> usize {
    (len + NLA_ALIGNTO - 1) & !(NLA_ALIGNTO - 1)
}

fn push_nla(buf: &mut Vec<u8>, nla_type: u16, payload: &[u8]) {
    let nla_len = (4 + payload.len()) as u16;
    buf.extend_from_slice(&nla_len.to_ne_bytes());
    buf.extend_from_slice(&nla_type.to_ne_bytes());
    buf.extend_from_slice(payload);
    let pad = nla_align(payload.len()) - payload.len();
    buf.resize(buf.len() + pad, 0);
}

fn finalize_nlmsg(buf: &mut Vec<u8>, msg_type: u16, flags: u16, seq: u32) {
    let total_len = buf.len() as u32;
    buf[0..4].copy_from_slice(&total_len.to_ne_bytes());
    buf[4..6].copy_from_slice(&msg_type.to_ne_bytes());
    buf[6..8].copy_from_slice(&flags.to_ne_bytes());
    buf[8..12].copy_from_slice(&seq.to_ne_bytes());
    buf[12..16].copy_from_slice(&0u32.to_ne_bytes());
}

/// Builds a `CTRL_CMD_GETFAMILY` request to resolve the dynamic `wireguard` family ID.
pub fn build_get_family_id_msg(seq: u32, family_name: &str) -> Vec<u8> {
    let mut buf = Vec::with_capacity(64);
    buf.resize(NLMSG_HDRLEN, 0);
    // struct genlmsghdr: cmd, version, reserved (2 bytes)
    buf.extend_from_slice(&[CTRL_CMD_GETFAMILY, 1, 0, 0]);
    let mut cstr = family_name.as_bytes().to_vec();
    cstr.push(0);
    push_nla(&mut buf, CTRL_ATTR_FAMILY_NAME, &cstr);
    finalize_nlmsg(&mut buf, GENL_ID_CTRL, NLM_F_REQUEST, seq);
    buf
}

/// Builds a `WG_CMD_GET_DEVICE` request strictly for an Orchestra-owned `orch-*` interface.
pub fn build_wg_get_device_msg(
    family_id: u16,
    seq: u32,
    interface: &str,
) -> Result<Vec<u8>, MeshError> {
    if !is_orchestra_mesh_interface(interface) {
        return Err(MeshError::TunnelError(format!(
            "refusing WireGuard genetlink op on non-Orchestra interface '{interface}'"
        )));
    }
    let mut buf = Vec::with_capacity(64);
    buf.resize(NLMSG_HDRLEN, 0);
    buf.extend_from_slice(&[WG_CMD_GET_DEVICE, WG_GENL_VERSION, 0, 0]);
    let mut cstr = interface.as_bytes().to_vec();
    cstr.push(0);
    push_nla(&mut buf, WGDEVICE_A_IFNAME, &cstr);
    finalize_nlmsg(
        &mut buf,
        family_id,
        NLM_F_REQUEST | NLM_F_DUMP,
        seq,
    );
    Ok(buf)
}

/// Builds a `WG_CMD_SET_DEVICE` request updating `listen_port` and/or 32-byte `private_key`
/// strictly for an Orchestra-owned `orch-*` interface.
pub fn build_wg_set_device_msg(
    family_id: u16,
    seq: u32,
    interface: &str,
    listen_port: Option<u16>,
    private_key: Option<[u8; 32]>,
) -> Result<Vec<u8>, MeshError> {
    if !is_orchestra_mesh_interface(interface) {
        return Err(MeshError::TunnelError(format!(
            "refusing WireGuard genetlink op on non-Orchestra interface '{interface}'"
        )));
    }
    let mut buf = Vec::with_capacity(96);
    buf.resize(NLMSG_HDRLEN, 0);
    buf.extend_from_slice(&[WG_CMD_SET_DEVICE, WG_GENL_VERSION, 0, 0]);
    let mut cstr = interface.as_bytes().to_vec();
    cstr.push(0);
    push_nla(&mut buf, WGDEVICE_A_IFNAME, &cstr);
    if let Some(port) = listen_port {
        push_nla(&mut buf, WGDEVICE_A_LISTEN_PORT, &port.to_ne_bytes());
    }
    if let Some(key) = private_key {
        push_nla(&mut buf, WGDEVICE_A_PRIVATE_KEY, &key);
    }
    finalize_nlmsg(
        &mut buf,
        family_id,
        NLM_F_REQUEST | NLM_F_ACK,
        seq,
    );
    Ok(buf)
}

/// Parses `CTRL_ATTR_FAMILY_ID` from a `CTRL_CMD_GETFAMILY` reply buffer.
pub fn parse_family_id(reply: &[u8]) -> Option<u16> {
    let mut off = NLMSG_HDRLEN + GENL_HDRLEN;
    while off + 4 <= reply.len() {
        let nla_len = u16::from_ne_bytes([reply[off], reply[off + 1]]) as usize;
        let nla_type = u16::from_ne_bytes([reply[off + 2], reply[off + 3]]);
        if nla_len < 4 || off + nla_len > reply.len() {
            break;
        }
        if nla_type == CTRL_ATTR_FAMILY_ID && nla_len >= 6 {
            return Some(u16::from_ne_bytes([reply[off + 4], reply[off + 5]]));
        }
        off += nla_align(nla_len);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wg_genetlink_framing_and_orchestra_guard() {
        let fam_msg = build_get_family_id_msg(1, WG_GENL_NAME);
        let len = u32::from_ne_bytes(fam_msg[0..4].try_into().unwrap()) as usize;
        assert_eq!(len, fam_msg.len());
        assert_eq!(u16::from_ne_bytes(fam_msg[4..6].try_into().unwrap()), GENL_ID_CTRL);

        assert!(build_wg_get_device_msg(25, 2, "cilium_host").is_err());
        assert!(build_wg_set_device_msg(25, 2, "cali0", Some(51820), None).is_err());

        let set_msg =
            build_wg_set_device_msg(25, 3, "orch-net0", Some(51820), Some([7u8; 32])).unwrap();
        let set_len = u32::from_ne_bytes(set_msg[0..4].try_into().unwrap()) as usize;
        assert_eq!(set_len, set_msg.len());
        assert_eq!(u16::from_ne_bytes(set_msg[4..6].try_into().unwrap()), 25);
        assert_eq!(set_msg[NLMSG_HDRLEN], WG_CMD_SET_DEVICE);
        assert_eq!(set_msg[NLMSG_HDRLEN + 1], WG_GENL_VERSION);
    }

    #[test]
    fn test_parse_family_id() {
        let mut reply = vec![0u8; NLMSG_HDRLEN + GENL_HDRLEN];
        push_nla(&mut reply, CTRL_ATTR_FAMILY_ID, &29u16.to_ne_bytes());
        assert_eq!(parse_family_id(&reply), Some(29));
    }
}
