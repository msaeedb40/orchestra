//! Orchestra-owned Linux networking operations and read-only host probes.
//!
//! Uses Linux Netlink sockets and `/sys`/`/proc` interfaces directly instead
//! of shelling out to external commands for normal inspection operations.

pub mod backend;
pub mod capabilities;
pub mod interfaces;
pub mod namespaces;
pub mod netlink;
pub mod routes;
pub mod wg_genetlink;
