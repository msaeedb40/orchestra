//! BGP Finite State Machine (RFC 4271 subset for Orchestra Mesh peering).

use serde::{Deserialize, Serialize};

/// BGP session states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BgpState {
    #[default]
    Idle,
    Connect,
    Active,
    OpenSent,
    OpenConfirm,
    Established,
}

impl std::fmt::Display for BgpState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Idle => write!(f, "Idle"),
            Self::Connect => write!(f, "Connect"),
            Self::Active => write!(f, "Active"),
            Self::OpenSent => write!(f, "OpenSent"),
            Self::OpenConfirm => write!(f, "OpenConfirm"),
            Self::Established => write!(f, "Established"),
        }
    }
}

/// Events driving the BGP session FSM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgpEvent {
    Start,
    TcpConnected,
    TcpConnectionFailed,
    ReceivedOpen,
    ReceivedKeepalive,
    ReceivedNotification,
    Stop,
}

/// Computes the next BGP FSM state for a given `(state, event)` pair.
pub fn transition(state: BgpState, event: BgpEvent) -> BgpState {
    use BgpEvent::*;
    use BgpState::*;

    match (state, event) {
        (_, Stop) | (_, ReceivedNotification) => Idle,
        (Idle, Start) => Connect,
        (Connect, TcpConnected) | (Active, TcpConnected) => OpenSent,
        (Connect, TcpConnectionFailed) => Active,
        (OpenSent, ReceivedOpen) => OpenConfirm,
        (OpenConfirm, ReceivedKeepalive) => Established,
        (Established, ReceivedKeepalive) => Established,
        _ => state,
    }
}
