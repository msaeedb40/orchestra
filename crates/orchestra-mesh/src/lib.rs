//! Orchestra Mesh — CNI-agnostic, eBPF-powered multi-cluster networking system.
//!
//! Connects heterogeneous Kubernetes clusters (Cilium or Calico) without
//! depending on Cilium Cluster Mesh or Calico's native multi-cluster mesh.

pub mod agent;
pub mod cluster_registry;
pub mod connectivity;
pub mod conntrack;
pub mod control_plane;
pub mod data_plane;
pub mod encapsulation;
pub mod encryption;
pub mod error;
pub mod forwarding;
pub mod health;
pub mod identity;
pub mod load_balancing;
pub mod policy;
pub mod reconciliation;
pub mod routing;
pub mod service_discovery;
pub mod trust;
pub mod tunnel;

pub use control_plane::MeshControlPlane;
pub use error::MeshError;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::HealthState;
    use crate::policy::{MeshAccessPolicy, PolicyAction};
    use crate::service_discovery::MeshEndpoint;
    use orchestra_core::network::CniPlugin;
    use orchestra_ebpf::{ProgramInfo, ProgramOwner, ProgramType};
    use std::net::{IpAddr, Ipv4Addr};

    #[test]
    fn test_heterogeneous_cilium_calico_mesh_lifecycle() {
        let mut mesh = MeshControlPlane::new();

        // Must enable and init before joining.
        assert!(mesh.init().is_err());
        mesh.enable();
        mesh.init().unwrap();

        mesh.join_cluster(
            "cluster-a",
            CniPlugin::Cilium,
            "10.244.0.0/16".parse().unwrap(),
            "10.96.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            51820,
        )
        .unwrap();

        mesh.join_cluster(
            "cluster-b",
            CniPlugin::Calico,
            "10.245.0.0/16".parse().unwrap(),
            "10.97.0.0/16".parse().unwrap(),
            IpAddr::V4(Ipv4Addr::new(172, 19, 0, 2)),
            51820,
        )
        .unwrap();

        let status = mesh.status();
        assert!(status.enabled);
        assert!(status.initialized);
        assert_eq!(status.cluster_count, 2);
        assert_eq!(status.tunnel_count, 1);
        assert_eq!(status.route_count, 2);

        // Export same logical service from both Cilium and Calico clusters.
        mesh.export_service(
            "cluster-a",
            "payments",
            "checkout",
            vec![MeshEndpoint {
                cluster_name: "cluster-a".to_string(),
                ip: IpAddr::V4(Ipv4Addr::new(10, 244, 1, 10)),
                port: 8080,
                protocol: "TCP".to_string(),
                healthy: true,
                weight: 100,
            }],
        )
        .unwrap();

        mesh.export_service(
            "cluster-b",
            "payments",
            "checkout",
            vec![MeshEndpoint {
                cluster_name: "cluster-b".to_string(),
                ip: IpAddr::V4(Ipv4Addr::new(10, 245, 2, 20)),
                port: 8080,
                protocol: "TCP".to_string(),
                healthy: true,
                weight: 100,
            }],
        )
        .unwrap();

        let svc = mesh.discovery.get("payments", "checkout").unwrap();
        assert_eq!(svc.fqdn, "checkout.payments.mesh.local");

        // Local-cluster preference selects cluster-a first.
        let selected = mesh
            .load_balancer
            .select_endpoint(svc, "cluster-a", &mesh.health)
            .unwrap();
        assert_eq!(selected.cluster_name, "cluster-a");

        // When cluster-a becomes unhealthy, failover selects cluster-b.
        mesh.health
            .record_cluster_health("cluster-a", HealthState::Unhealthy, 0);
        let failover = mesh
            .load_balancer
            .select_endpoint(svc, "cluster-a", &mesh.health)
            .unwrap();
        assert_eq!(failover.cluster_name, "cluster-b");

        // Policy enforcement.
        mesh.policy.add_policy(MeshAccessPolicy {
            name: "deny-prod-db".to_string(),
            source_cluster: Some("cluster-a".to_string()),
            source_namespace: "default".to_string(),
            target_cluster: Some("cluster-b".to_string()),
            target_namespace: "db".to_string(),
            target_service: None,
            action: PolicyAction::Deny,
        });
        assert!(
            mesh.policy
                .authorize("cluster-a", "default", "cluster-b", "db", "postgres")
                .is_err()
        );

        // deJoin removes cluster-b, its tunnels, routes, and endpoints.
        mesh.dejoin_cluster("cluster-b").unwrap();
        assert_eq!(mesh.status().cluster_count, 1);
        assert_eq!(mesh.status().tunnel_count, 0);
        assert_eq!(mesh.status().route_count, 0);
    }

    #[test]
    fn test_mesh_dataplane_preserves_cni_ebpf_programs() {
        let mut dp = data_plane::MeshDataPlane::new();
        dp.ebpf_programs
            .register_checked(ProgramInfo {
                name: "cilium_bpf_lxc".to_string(),
                program_type: ProgramType::TcIngress,
                target_interface: "lxc0".to_string(),
                owner: ProgramOwner::Cilium,
                is_loaded: true,
                instructions: 1024,
            })
            .unwrap();

        dp.attach_mesh_hook("orch-wg0").unwrap();
        assert_eq!(dp.ebpf_programs.list().len(), 2);

        dp.clear();
        // Orchestra hook removed, Cilium program untouched.
        assert_eq!(dp.ebpf_programs.list().len(), 1);
        assert_eq!(dp.ebpf_programs.list()[0].name, "cilium_bpf_lxc");
    }
}
