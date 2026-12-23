//! Federation gateway boundary for inter-domain traffic forwarding.

use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// Gateway terminating cross-domain federation routes (and optional WireGuard).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederationGateway {
    pub domain: String,
    pub name: String,
    pub endpoint_ip: IpAddr,
    pub wireguard_enabled: bool,
    pub wireguard_port: Option<u16>,
}
