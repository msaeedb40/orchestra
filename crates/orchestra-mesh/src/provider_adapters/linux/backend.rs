//! Backend abstraction for Orchestra-owned Linux networking operations.
//!
//! Decouples callers from the underlying kernel transport so `ip`/`wg` CLI
//! invocations can be swapped for native Netlink APIs without changing control-plane
//! or reconciliation logic.

use crate::error::MeshError;
use crate::provider_adapters::linux::routes::{
    delete_orchestra_route, delete_orchestra_rule, ensure_orchestra_rule, replace_orchestra_route,
};
use crate::tunnel::wireguard::{
    WireGuardPeerSpec, configure_peer, delete_interface, ensure_interface, remove_peer,
};
use ipnet::Ipv4Net;
use std::net::IpAddr;

/// Abstract backend for managing Orchestra-owned routes, policy rules, and WireGuard peers.
pub trait NetworkBackend: Send + Sync {
    fn ensure_route(
        &self,
        destination: Ipv4Net,
        interface: &str,
        gateway: Option<IpAddr>,
    ) -> Result<(), MeshError>;

    fn delete_route(&self, destination: Ipv4Net, interface: &str) -> Result<(), MeshError>;

    fn ensure_rule(&self, destination: Ipv4Net) -> Result<(), MeshError>;

    fn delete_rule(&self, destination: Ipv4Net) -> Result<(), MeshError>;

    fn ensure_wireguard_interface(
        &self,
        interface: &str,
        listen_port: u16,
        private_key: &str,
        mtu: u16,
    ) -> Result<(), MeshError>;

    fn delete_wireguard_interface(&self, interface: &str) -> Result<(), MeshError>;

    fn configure_wireguard_peer(
        &self,
        interface: &str,
        peer: &WireGuardPeerSpec,
    ) -> Result<(), MeshError>;

    fn remove_wireguard_peer(&self, interface: &str, public_key: &str) -> Result<(), MeshError>;
}

/// Default backend delegating to Orchestra-guarded `ip` and `wg` helpers.
#[derive(Debug, Default, Clone, Copy)]
pub struct IpWgBackend;

impl NetworkBackend for IpWgBackend {
    fn ensure_route(
        &self,
        destination: Ipv4Net,
        interface: &str,
        gateway: Option<IpAddr>,
    ) -> Result<(), MeshError> {
        replace_orchestra_route(destination, interface, gateway)
    }

    fn delete_route(&self, destination: Ipv4Net, interface: &str) -> Result<(), MeshError> {
        delete_orchestra_route(destination, interface)
    }

    fn ensure_rule(&self, destination: Ipv4Net) -> Result<(), MeshError> {
        ensure_orchestra_rule(destination)
    }

    fn delete_rule(&self, destination: Ipv4Net) -> Result<(), MeshError> {
        delete_orchestra_rule(destination)
    }

    fn ensure_wireguard_interface(
        &self,
        interface: &str,
        listen_port: u16,
        private_key: &str,
        mtu: u16,
    ) -> Result<(), MeshError> {
        ensure_interface(interface, listen_port, private_key, mtu)
    }

    fn delete_wireguard_interface(&self, interface: &str) -> Result<(), MeshError> {
        delete_interface(interface)
    }

    fn configure_wireguard_peer(
        &self,
        interface: &str,
        peer: &WireGuardPeerSpec,
    ) -> Result<(), MeshError> {
        configure_peer(interface, peer)
    }

    fn remove_wireguard_peer(&self, interface: &str, public_key: &str) -> Result<(), MeshError> {
        remove_peer(interface, public_key)
    }
}
