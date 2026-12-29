//! Idempotent teardown of Orchestra-owned host networking resources.
//!
//! Cleans up only Orchestra Mesh artifacts (`orch-*` WireGuard interface,
//! table `200` routes/rules, `inet orchestra_mesh` nftables table, and
//! `/sys/fs/bpf/orchestra/mesh/*` pins) without disturbing Cilium, Calico,
//! or Kubernetes networking.

use crate::error::MeshError;
use crate::provider_adapters::linux::backend::NetworkBackend;
use crate::provider_adapters::linux::interfaces::is_orchestra_mesh_interface;
use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};

/// Summary of resources removed during a mesh teardown pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeardownReport {
    pub interface: String,
    pub routes_removed: usize,
    pub rules_removed: usize,
    pub interface_deleted: bool,
    pub errors: Vec<String>,
}

/// Removes Orchestra-owned routes, policy rules, and the `orch-*` WireGuard
/// interface via `backend`. Refuses to operate on non-Orchestra interfaces.
pub fn teardown_network_resources(
    backend: &dyn NetworkBackend,
    tunnel_interface: &str,
    routes: &[Ipv4Net],
    rules: &[Ipv4Net],
) -> Result<TeardownReport, MeshError> {
    if !is_orchestra_mesh_interface(tunnel_interface) {
        return Err(MeshError::DataplaneError(format!(
            "refusing to tear down non-Orchestra interface '{tunnel_interface}'"
        )));
    }

    let mut report = TeardownReport {
        interface: tunnel_interface.to_string(),
        ..TeardownReport::default()
    };

    for prefix in routes {
        match backend.delete_route(*prefix, tunnel_interface) {
            Ok(()) => report.routes_removed += 1,
            Err(e) => report.errors.push(format!("route {prefix}: {e}")),
        }
    }

    for prefix in rules {
        match backend.delete_rule(*prefix) {
            Ok(()) => report.rules_removed += 1,
            Err(e) => report.errors.push(format!("rule {prefix}: {e}")),
        }
    }

    match backend.delete_wireguard_interface(tunnel_interface) {
        Ok(()) => report.interface_deleted = true,
        Err(e) => report
            .errors
            .push(format!("interface {tunnel_interface}: {e}")),
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tunnel::wireguard::WireGuardPeerSpec;
    use std::net::IpAddr;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockBackend {
        ops: Mutex<Vec<String>>,
    }

    impl NetworkBackend for MockBackend {
        fn ensure_route(
            &self,
            _: Ipv4Net,
            _: &str,
            _: Option<IpAddr>,
        ) -> Result<(), MeshError> {
            Ok(())
        }
        fn delete_route(&self, destination: Ipv4Net, iface: &str) -> Result<(), MeshError> {
            self.ops
                .lock()
                .unwrap()
                .push(format!("del-route:{destination}:{iface}"));
            Ok(())
        }
        fn ensure_rule(&self, _: Ipv4Net) -> Result<(), MeshError> {
            Ok(())
        }
        fn delete_rule(&self, destination: Ipv4Net) -> Result<(), MeshError> {
            self.ops
                .lock()
                .unwrap()
                .push(format!("del-rule:{destination}"));
            Ok(())
        }
        fn ensure_wireguard_interface(
            &self,
            _: &str,
            _: u16,
            _: &str,
            _: u16,
        ) -> Result<(), MeshError> {
            Ok(())
        }
        fn delete_wireguard_interface(&self, iface: &str) -> Result<(), MeshError> {
            self.ops.lock().unwrap().push(format!("del-iface:{iface}"));
            Ok(())
        }
        fn configure_wireguard_peer(&self, _: &str, _: &WireGuardPeerSpec) -> Result<(), MeshError> {
            Ok(())
        }
        fn remove_wireguard_peer(&self, _: &str, _: &str) -> Result<(), MeshError> {
            Ok(())
        }
    }

    #[test]
    fn test_teardown_protects_provider_interfaces_and_cleans_orchestra() {
        let backend = MockBackend::default();
        let cidr: Ipv4Net = "10.36.0.0/16".parse().unwrap();

        assert!(teardown_network_resources(&backend, "cilium_host", &[cidr], &[cidr]).is_err());
        assert!(teardown_network_resources(&backend, "cali0", &[cidr], &[cidr]).is_err());

        let report =
            teardown_network_resources(&backend, "orch-net0", &[cidr], &[cidr]).unwrap();
        assert_eq!(report.routes_removed, 1);
        assert_eq!(report.rules_removed, 1);
        assert!(report.interface_deleted);
        assert!(report.errors.is_empty());

        let ops = backend.ops.lock().unwrap().clone();
        assert_eq!(
            ops,
            vec![
                "del-route:10.36.0.0/16:orch-net0",
                "del-rule:10.36.0.0/16",
                "del-iface:orch-net0"
            ]
        );
    }
}
