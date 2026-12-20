//! Read-only network metadata retrieved from CNI providers and Linux networking APIs.

use ipnet::Ipv4Net;
use orchestra_core::network::CniPlugin;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// Summary of a Linux network interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceInfo {
    pub name: String,
    pub index: u32,
    pub mtu: u32,
    pub is_up: bool,
    pub addresses: Vec<IpAddr>,
}

/// Summary of a Linux routing table entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteInfo {
    pub destination: Ipv4Net,
    pub gateway: Option<IpAddr>,
    pub output_interface: Option<String>,
    pub table: u32,
}

/// Read-only network metadata discovered from a local CNI provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkInfo {
    pub provider: CniPlugin,
    pub pod_cidrs: Vec<Ipv4Net>,
    pub service_cidr: Option<Ipv4Net>,
    pub interfaces: Vec<InterfaceInfo>,
    pub bpf_pin_root: Option<String>,
    pub encapsulation_mode: Option<String>,
}
