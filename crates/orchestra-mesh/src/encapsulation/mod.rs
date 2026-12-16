//! Packet encapsulation for CNI-agnostic cross-cluster transport.

use serde::{Deserialize, Serialize};

/// Provider-neutral encapsulation format for cross-cluster traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EncapsulationType {
    #[default]
    WireGuardUdp,
    Geneve,
    Vxlan,
}

/// Encapsulation header metadata attached to cross-cluster packets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncapsulationHeader {
    pub encap_type: EncapsulationType,
    pub vni_or_mark: u32,
    pub mtu: u16,
}

impl Default for EncapsulationHeader {
    fn default() -> Self {
        Self {
            encap_type: EncapsulationType::WireGuardUdp,
            vni_or_mark: 0x4f52_4348, // "ORCH"
            mtu: 1420,
        }
    }
}
