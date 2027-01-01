//! Native Linux `rtnetlink` message builders and socket operations for Orchestra Mesh.
//!
//! Strictly scoped to Orchestra-owned resources:
//! - Interfaces starting with `orch-`
//! - Dedicated routing table `ORCHESTRA_ROUTE_TABLE` (200)
//! - Policy-routing rule priority `ORCHESTRA_RULE_PRIORITY` (200)

use crate::error::MeshError;
use crate::provider_adapters::linux::interfaces::is_orchestra_mesh_interface;
use crate::provider_adapters::linux::routes::{ORCHESTRA_ROUTE_TABLE, ORCHESTRA_RULE_PRIORITY};
use ipnet::Ipv4Net;
use std::net::Ipv4Addr;

// Linux rtnetlink constants (stable kernel ABI, usable in cross-platform unit tests).
pub const NLMSG_HDRLEN: usize = 16;
pub const NLMSG_ERROR: u16 = 2;
pub const NLM_F_REQUEST: u16 = 0x0001;
pub const NLM_F_ACK: u16 = 0x0004;
pub const NLM_F_EXCL: u16 = 0x0200;
pub const NLM_F_CREATE: u16 = 0x0400;
pub const NLM_F_REPLACE: u16 = 0x0100;

pub const RTM_NEWROUTE: u16 = 24;
pub const RTM_DELROUTE: u16 = 25;
pub const RTM_NEWRULE: u16 = 32;
pub const RTM_DELRULE: u16 = 33;

pub const AF_INET: u8 = 2;
pub const AF_INET6: u8 = 10;
pub const RT_TABLE_UNSPEC: u8 = 0;
pub const RTPROT_STATIC: u8 = 4;
pub const RT_SCOPE_UNIVERSE: u8 = 0;
pub const RT_SCOPE_LINK: u8 = 253;
pub const RTN_UNICAST: u8 = 1;

pub const RTA_DST: u16 = 1;
pub const RTA_OIF: u16 = 4;
pub const RTA_GATEWAY: u16 = 5;
pub const RTA_PRIORITY: u16 = 6;
pub const RTA_TABLE: u16 = 15;

pub const FRA_DST: u16 = 1;
pub const FRA_PRIORITY: u16 = 6;
pub const FRA_TABLE: u16 = 15;

const RTA_ALIGNTO: usize = 4;

fn nlmsg_align(len: usize) -> usize {
    (len + RTA_ALIGNTO - 1) & !(RTA_ALIGNTO - 1)
}

fn push_attr(buf: &mut Vec<u8>, rta_type: u16, value: &[u8]) {
    let rta_len = (4 + value.len()) as u16;
    buf.extend_from_slice(&rta_len.to_ne_bytes());
    buf.extend_from_slice(&rta_type.to_ne_bytes());
    buf.extend_from_slice(value);
    let pad = nlmsg_align(value.len()) - value.len();
    buf.resize(buf.len() + pad, 0);
}

fn finalize_nlmsg(buf: &mut [u8], msg_type: u16, flags: u16, seq: u32) {
    let total_len = buf.len() as u32;
    buf[0..4].copy_from_slice(&total_len.to_ne_bytes());
    buf[4..6].copy_from_slice(&msg_type.to_ne_bytes());
    buf[6..8].copy_from_slice(&flags.to_ne_bytes());
    buf[8..12].copy_from_slice(&seq.to_ne_bytes());
    // pid = 0 (kernel)
    buf[12..16].copy_from_slice(&0u32.to_ne_bytes());
}

/// Builds an `RTM_NEWROUTE` or `RTM_DELROUTE` message scoped to `ORCHESTRA_ROUTE_TABLE` (200).
pub fn build_route_msg(
    msg_type: u16,
    flags: u16,
    seq: u32,
    destination: Ipv4Net,
    oif_index: u32,
    gateway: Option<Ipv4Addr>,
) -> Vec<u8> {
    let mut buf = Vec::with_capacity(64);
    buf.resize(NLMSG_HDRLEN, 0);

    // struct rtmsg (12 bytes)
    let rtm_table = if ORCHESTRA_ROUTE_TABLE < 256 {
        ORCHESTRA_ROUTE_TABLE as u8
    } else {
        RT_TABLE_UNSPEC
    };
    let rtm_scope = if gateway.is_some() {
        RT_SCOPE_UNIVERSE
    } else {
        RT_SCOPE_LINK
    };
    buf.push(AF_INET); // rtm_family
    buf.push(destination.prefix_len()); // rtm_dst_len
    buf.push(0); // rtm_src_len
    buf.push(0); // rtm_tos
    buf.push(rtm_table); // rtm_table
    buf.push(RTPROT_STATIC); // rtm_protocol
    buf.push(rtm_scope); // rtm_scope
    buf.push(RTN_UNICAST); // rtm_type
    buf.extend_from_slice(&0u32.to_ne_bytes()); // rtm_flags

    push_attr(&mut buf, RTA_TABLE, &ORCHESTRA_ROUTE_TABLE.to_ne_bytes());
    push_attr(&mut buf, RTA_DST, &destination.addr().octets());
    push_attr(&mut buf, RTA_OIF, &oif_index.to_ne_bytes());
    if let Some(gw) = gateway {
        push_attr(&mut buf, RTA_GATEWAY, &gw.octets());
    }

    finalize_nlmsg(&mut buf, msg_type, flags, seq);
    buf
}

/// Builds an IPv6 `RTM_NEWROUTE` or `RTM_DELROUTE` message scoped to `ORCHESTRA_ROUTE_TABLE` (200).
pub fn build_ipv6_route_msg(
    msg_type: u16,
    flags: u16,
    seq: u32,
    destination: ipnet::Ipv6Net,
    oif_index: u32,
    gateway: Option<std::net::Ipv6Addr>,
) -> Vec<u8> {
    let mut buf = Vec::with_capacity(96);
    buf.resize(NLMSG_HDRLEN, 0);

    let rtm_table = if ORCHESTRA_ROUTE_TABLE < 256 {
        ORCHESTRA_ROUTE_TABLE as u8
    } else {
        RT_TABLE_UNSPEC
    };
    let rtm_scope = if gateway.is_some() {
        RT_SCOPE_UNIVERSE
    } else {
        RT_SCOPE_LINK
    };
    buf.push(AF_INET6);
    buf.push(destination.prefix_len());
    buf.push(0);
    buf.push(0);
    buf.push(rtm_table);
    buf.push(RTPROT_STATIC);
    buf.push(rtm_scope);
    buf.push(RTN_UNICAST);
    buf.extend_from_slice(&0u32.to_ne_bytes());

    push_attr(&mut buf, RTA_TABLE, &ORCHESTRA_ROUTE_TABLE.to_ne_bytes());
    push_attr(&mut buf, RTA_DST, &destination.addr().octets());
    push_attr(&mut buf, RTA_OIF, &oif_index.to_ne_bytes());
    if let Some(gw) = gateway {
        push_attr(&mut buf, RTA_GATEWAY, &gw.octets());
    }

    finalize_nlmsg(&mut buf, msg_type, flags, seq);
    buf
}

/// Builds an `RTM_NEWRULE` or `RTM_DELRULE` message scoped to
/// `ORCHESTRA_RULE_PRIORITY` (200) -> `ORCHESTRA_ROUTE_TABLE` (200).
pub fn build_rule_msg(msg_type: u16, flags: u16, seq: u32, destination: Ipv4Net) -> Vec<u8> {
    let mut buf = Vec::with_capacity(64);
    buf.resize(NLMSG_HDRLEN, 0);

    // struct fib_rule_hdr (12 bytes, same layout as rtmsg)
    let table_u8 = if ORCHESTRA_ROUTE_TABLE < 256 {
        ORCHESTRA_ROUTE_TABLE as u8
    } else {
        RT_TABLE_UNSPEC
    };
    buf.push(AF_INET); // family
    buf.push(destination.prefix_len()); // dst_len
    buf.push(0); // src_len
    buf.push(0); // tos
    buf.push(table_u8); // table
    buf.push(0); // res1
    buf.push(0); // res2
    buf.push(RTN_UNICAST); // action (FR_ACT_TO_TBL == 1)
    buf.extend_from_slice(&0u32.to_ne_bytes()); // flags

    push_attr(&mut buf, FRA_TABLE, &ORCHESTRA_ROUTE_TABLE.to_ne_bytes());
    push_attr(
        &mut buf,
        FRA_PRIORITY,
        &ORCHESTRA_RULE_PRIORITY.to_ne_bytes(),
    );
    push_attr(&mut buf, FRA_DST, &destination.addr().octets());

    finalize_nlmsg(&mut buf, msg_type, flags, seq);
    buf
}

/// Parses the errno from a Netlink `NLMSG_ERROR` ACK reply.
/// Returns `Ok(())` when errno == 0, or `Err(errno)` (negative kernel error code) otherwise.
pub fn parse_netlink_ack(reply: &[u8]) -> Result<(), i32> {
    if reply.len() < NLMSG_HDRLEN + 4 {
        return Err(-libc_einval());
    }
    let msg_type = u16::from_ne_bytes([reply[4], reply[5]]);
    if msg_type != NLMSG_ERROR {
        return Err(-libc_einval());
    }
    let errno = i32::from_ne_bytes([
        reply[NLMSG_HDRLEN],
        reply[NLMSG_HDRLEN + 1],
        reply[NLMSG_HDRLEN + 2],
        reply[NLMSG_HDRLEN + 3],
    ]);
    if errno == 0 { Ok(()) } else { Err(errno) }
}

#[cfg(target_os = "linux")]
fn libc_einval() -> i32 {
    libc::EINVAL
}

#[cfg(not(target_os = "linux"))]
fn libc_einval() -> i32 {
    22
}

#[cfg(target_os = "linux")]
fn send_rtnetlink(msg: &[u8], ignore_errno: Option<i32>) -> Result<(), MeshError> {
    unsafe {
        let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW, libc::NETLINK_ROUTE);
        if fd < 0 {
            return Err(MeshError::BgpError(format!(
                "failed to open NETLINK_ROUTE socket: {}",
                std::io::Error::last_os_error()
            )));
        }

        let mut local: libc::sockaddr_nl = std::mem::zeroed();
        local.nl_family = libc::AF_NETLINK as u16;
        if libc::bind(
            fd,
            (&local as *const libc::sockaddr_nl).cast::<libc::sockaddr>(),
            std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        ) < 0
        {
            let err = std::io::Error::last_os_error();
            libc::close(fd);
            return Err(MeshError::BgpError(format!(
                "failed to bind NETLINK_ROUTE socket: {err}"
            )));
        }

        let mut kernel: libc::sockaddr_nl = std::mem::zeroed();
        kernel.nl_family = libc::AF_NETLINK as u16;
        let sent = libc::sendto(
            fd,
            msg.as_ptr().cast::<libc::c_void>(),
            msg.len(),
            0,
            (&kernel as *const libc::sockaddr_nl).cast::<libc::sockaddr>(),
            std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        );
        if sent < 0 {
            let err = std::io::Error::last_os_error();
            libc::close(fd);
            return Err(MeshError::BgpError(format!(
                "rtnetlink sendto failed: {err}"
            )));
        }

        let mut buf = [0u8; 4096];
        let recvd = libc::recv(fd, buf.as_mut_ptr().cast::<libc::c_void>(), buf.len(), 0);
        libc::close(fd);
        if recvd < 0 {
            return Err(MeshError::BgpError(format!(
                "rtnetlink recv failed: {}",
                std::io::Error::last_os_error()
            )));
        }

        match parse_netlink_ack(&buf[..recvd as usize]) {
            Ok(()) => Ok(()),
            Err(errno) if Some(-errno) == ignore_errno => Ok(()),
            Err(errno) => Err(MeshError::BgpError(format!(
                "rtnetlink request rejected with errno {}: {}",
                -errno,
                std::io::Error::from_raw_os_error(-errno)
            ))),
        }
    }
}

#[cfg(target_os = "linux")]
fn resolve_orchestra_ifindex(interface: &str) -> Result<u32, MeshError> {
    if !is_orchestra_mesh_interface(interface) {
        return Err(MeshError::BgpError(format!(
            "refusing Netlink operation on non-Orchestra interface '{interface}'"
        )));
    }
    let cname = std::ffi::CString::new(interface)
        .map_err(|_| MeshError::BgpError(format!("invalid interface name '{interface}'")))?;
    let idx = unsafe { libc::if_nametoindex(cname.as_ptr()) };
    if idx == 0 {
        return Err(MeshError::BgpError(format!(
            "interface '{interface}' not found via if_nametoindex"
        )));
    }
    Ok(idx)
}

/// Replaces a route in `ORCHESTRA_ROUTE_TABLE` (200) via native `NETLINK_ROUTE`.
#[cfg(target_os = "linux")]
pub fn replace_orchestra_route_netlink(
    destination: Ipv4Net,
    interface: &str,
    gateway: Option<Ipv4Addr>,
) -> Result<(), MeshError> {
    let ifindex = resolve_orchestra_ifindex(interface)?;
    let msg = build_route_msg(
        RTM_NEWROUTE,
        NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_REPLACE,
        1,
        destination,
        ifindex,
        gateway,
    );
    send_rtnetlink(&msg, None)
}

/// Deletes a route from `ORCHESTRA_ROUTE_TABLE` (200) via native `NETLINK_ROUTE`.
#[cfg(target_os = "linux")]
pub fn delete_orchestra_route_netlink(
    destination: Ipv4Net,
    interface: &str,
) -> Result<(), MeshError> {
    let ifindex = resolve_orchestra_ifindex(interface)?;
    let msg = build_route_msg(
        RTM_DELROUTE,
        NLM_F_REQUEST | NLM_F_ACK,
        1,
        destination,
        ifindex,
        None,
    );
    send_rtnetlink(&msg, Some(libc::ESRCH))
}

/// Idempotently installs an Orchestra policy rule (`prio 200 -> table 200`) via native `NETLINK_ROUTE`.
#[cfg(target_os = "linux")]
pub fn ensure_orchestra_rule_netlink(destination: Ipv4Net) -> Result<(), MeshError> {
    let msg = build_rule_msg(
        RTM_NEWRULE,
        NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_EXCL,
        1,
        destination,
    );
    send_rtnetlink(&msg, Some(libc::EEXIST))
}

/// Deletes an Orchestra policy rule (`prio 200 -> table 200`) via native `NETLINK_ROUTE`.
#[cfg(target_os = "linux")]
pub fn delete_orchestra_rule_netlink(destination: Ipv4Net) -> Result<(), MeshError> {
    let msg = build_rule_msg(RTM_DELRULE, NLM_F_REQUEST | NLM_F_ACK, 1, destination);
    send_rtnetlink(&msg, Some(libc::ENOENT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_route_msg_header_and_table() {
        let dest: Ipv4Net = "10.36.0.0/16".parse().unwrap();
        let msg = build_route_msg(
            RTM_NEWROUTE,
            NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_REPLACE,
            42,
            dest,
            7,
            Some(Ipv4Addr::new(10, 200, 0, 1)),
        );
        let len = u32::from_ne_bytes(msg[0..4].try_into().unwrap()) as usize;
        assert_eq!(len, msg.len());
        assert_eq!(
            u16::from_ne_bytes(msg[4..6].try_into().unwrap()),
            RTM_NEWROUTE
        );
        assert_eq!(u32::from_ne_bytes(msg[8..12].try_into().unwrap()), 42);
        // rtm_family = AF_INET, rtm_dst_len = 16, rtm_table = 200
        assert_eq!(msg[NLMSG_HDRLEN], AF_INET);
        assert_eq!(msg[NLMSG_HDRLEN + 1], 16);
        assert_eq!(msg[NLMSG_HDRLEN + 4], ORCHESTRA_ROUTE_TABLE as u8);
        assert_eq!(msg[NLMSG_HDRLEN + 6], RT_SCOPE_UNIVERSE);
    }

    #[test]
    fn test_build_rule_msg_header_and_priority() {
        let dest: Ipv4Net = "10.200.0.11/32".parse().unwrap();
        let msg = build_rule_msg(
            RTM_NEWRULE,
            NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_EXCL,
            9,
            dest,
        );
        let len = u32::from_ne_bytes(msg[0..4].try_into().unwrap()) as usize;
        assert_eq!(len, msg.len());
        assert_eq!(
            u16::from_ne_bytes(msg[4..6].try_into().unwrap()),
            RTM_NEWRULE
        );
        assert_eq!(msg[NLMSG_HDRLEN], AF_INET);
        assert_eq!(msg[NLMSG_HDRLEN + 1], 32);
        assert_eq!(msg[NLMSG_HDRLEN + 4], ORCHESTRA_ROUTE_TABLE as u8);
    }

    #[test]
    fn test_parse_netlink_ack_ok_and_error() {
        let mut ok = vec![0u8; NLMSG_HDRLEN + 4];
        ok[4..6].copy_from_slice(&NLMSG_ERROR.to_ne_bytes());
        assert_eq!(parse_netlink_ack(&ok), Ok(()));

        let mut err = ok.clone();
        err[NLMSG_HDRLEN..NLMSG_HDRLEN + 4].copy_from_slice(&(-17i32).to_ne_bytes());
        assert_eq!(parse_netlink_ack(&err), Err(-17));
    }
}
