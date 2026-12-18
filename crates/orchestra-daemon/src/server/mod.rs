//! gRPC server implementation and service handlers.

use crate::state::DaemonState;
use orchestra_api::cluster::ClusterSpec as ProtoClusterSpec;
use orchestra_api::cluster::cluster_service_server::ClusterService;
use orchestra_api::cluster::{
    ClusterInfo, ClusterStatus as ProtoClusterStatus, CreateClusterRequest, CreateClusterResponse,
    DeleteClusterRequest, DeleteClusterResponse, GetClusterRequest, GetClusterResponse,
    ListClustersRequest, ListClustersResponse, StartClusterRequest, StartClusterResponse,
    StopClusterRequest, StopClusterResponse,
};
use orchestra_api::ebpf::ebpf_service_server::EbpfService;
use orchestra_api::ebpf::*;
use orchestra_api::mesh::mesh_service_server::MeshService;
use orchestra_api::mesh::*;
use orchestra_api::network::network_service_server::NetworkService;
use orchestra_api::network::*;
use orchestra_api::node::node_service_server::NodeService;
use orchestra_api::node::*;
use orchestra_api::system::system_service_server::SystemService;
use orchestra_api::system::*;
use orchestra_common::identifiers::{ClusterId, NodeId};
use orchestra_core::cluster::{Cluster, ClusterSpec as CoreClusterSpec, ClusterState};
use orchestra_core::node::{Node, NodeRole, NodeState};
use orchestra_core::traits::RuntimeProvider;
use orchestra_storage::database::Database;
use orchestra_storage::repository::cluster::{
    delete_cluster, get_cluster, get_cluster_by_name, list_clusters, save_cluster,
};
use orchestra_storage::repository::node::{delete_node, list_nodes, save_node};
use tonic::{Request, Response, Status};
use tracing::info;

#[derive(Clone)]
pub struct GrpcServer {
    state: DaemonState,
}

impl GrpcServer {
    pub fn new(state: DaemonState) -> Self {
        Self { state }
    }

    pub fn state(&self) -> &DaemonState {
        &self.state
    }
}

async fn resolve_cluster(db: &Database, name_or_id: &str) -> Result<Cluster, Status> {
    if let Some(cluster) = get_cluster_by_name(db, name_or_id)
        .await
        .map_err(|e| Status::internal(e.to_string()))?
    {
        return Ok(cluster);
    }

    get_cluster(db, &ClusterId::new(name_or_id))
        .await
        .map_err(|e| Status::internal(e.to_string()))?
        .ok_or_else(|| Status::not_found(format!("Cluster '{name_or_id}' not found")))
}

fn node_to_proto_info(node: &Node) -> NodeInfo {
    NodeInfo {
        id: node.id.to_string(),
        cluster_id: node.cluster_id.to_string(),
        name: node.name.clone(),
        role: node.role.to_string(),
        state: node.status.state.to_string(),
        ip_address: node
            .status
            .internal_ip
            .map(|ip| ip.to_string())
            .unwrap_or_default(),
        container_id: node.status.container_id.clone().unwrap_or_default(),
    }
}

fn parse_node_role(role: &str) -> Result<NodeRole, Status> {
    match role.trim().to_ascii_lowercase().as_str() {
        "" | "worker" => Ok(NodeRole::Worker),
        "control-plane" | "control_plane" | "controlplane" | "cp" => Ok(NodeRole::ControlPlane),
        other => Err(Status::invalid_argument(format!(
            "Invalid node role '{other}'; expected 'worker' or 'control-plane'"
        ))),
    }
}

fn next_node_name(cluster_name: &str, role: NodeRole, existing: &[Node]) -> String {
    let prefix = match role {
        NodeRole::ControlPlane => format!("{cluster_name}-cp-"),
        NodeRole::Worker => format!("{cluster_name}-worker-"),
    };
    let mut idx = 0usize;
    loop {
        let candidate = format!("{prefix}{idx}");
        if !existing.iter().any(|n| n.name == candidate) {
            return candidate;
        }
        idx += 1;
    }
}

fn core_to_proto_spec(spec: &CoreClusterSpec) -> ProtoClusterSpec {
    ProtoClusterSpec {
        name: spec.name.clone(),
        kubernetes_version: spec.kubernetes_version.clone(),
        control_plane_nodes: spec.control_plane_nodes as u32,
        worker_nodes: spec.worker_nodes as u32,
        node_image: spec.node_image.clone(),
        cni_plugin: spec.cni_plugin.to_string(),
        service_proxy_mode: spec.service_proxy_mode.to_string(),
        pod_cidr: spec.pod_cidr.clone(),
        service_cidr: spec.service_cidr.clone(),
        api_server_port: spec.api_server_port as u32,
    }
}

fn cluster_to_proto_info(cluster: &Cluster) -> ClusterInfo {
    ClusterInfo {
        id: cluster.id.to_string(),
        spec: Some(core_to_proto_spec(&cluster.spec)),
        status: Some(ProtoClusterStatus {
            state: cluster.status.state.to_string(),
            control_plane_nodes: cluster.status.desired_control_planes as u32,
            worker_nodes: cluster.status.desired_workers as u32,
            api_endpoint: String::new(),
            created_at: None,
            updated_at: None,
        }),
    }
}

#[tonic::async_trait]
impl SystemService for GrpcServer {
    async fn ping(&self, _request: Request<PingRequest>) -> Result<Response<PingResponse>, Status> {
        Ok(Response::new(PingResponse {
            message: "pong".to_string(),
            timestamp: chrono::Utc::now().timestamp(),
        }))
    }

    async fn get_system_info(
        &self,
        _request: Request<GetSystemInfoRequest>,
    ) -> Result<Response<GetSystemInfoResponse>, Status> {
        let isolation_audit = self.state.isolation.audit();
        info!(
            cgroup_v2 = isolation_audit.cgroup_v2_ready,
            controllers = ?isolation_audit.controllers,
            "Serving system info"
        );

        Ok(Response::new(GetSystemInfoResponse {
            daemon_version: env!("CARGO_PKG_VERSION").to_string(),
            git_commit: "HEAD".to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            uptime_seconds: 0,
        }))
    }
}

#[tonic::async_trait]
impl ClusterService for GrpcServer {
    async fn create_cluster(
        &self,
        request: Request<CreateClusterRequest>,
    ) -> Result<Response<CreateClusterResponse>, Status> {
        let req = request.into_inner();
        let spec_proto = req
            .spec
            .ok_or_else(|| Status::invalid_argument("spec is required"))?;

        info!(cluster = %spec_proto.name, "Creating new cluster via API");

        // Validate security policy for node launch
        if let Err(e) = self.state.security_policy.validate_node_launch(
            orchestra_core::node::NodeRole::ControlPlane,
            self.state.security_policy.allow_privileged,
            &[],
            &[],
        ) {
            let _ = self.state.audit.log_action(
                "grpc-client",
                "cluster.create",
                &format!("cluster:{}", spec_proto.name),
                orchestra_security::AuditOutcome::Denied,
                serde_json::json!({"error": e.to_string()}),
            );
            return Err(Status::permission_denied(format!(
                "Security policy violation: {e}"
            )));
        }

        let mut spec = CoreClusterSpec::new(&spec_proto.name, &spec_proto.kubernetes_version);
        if spec_proto.control_plane_nodes > 0 {
            spec.control_plane_nodes = spec_proto.control_plane_nodes as usize;
        }
        if spec_proto.worker_nodes > 0 {
            spec.worker_nodes = spec_proto.worker_nodes as usize;
        }
        if !spec_proto.node_image.is_empty() {
            spec.node_image = spec_proto.node_image;
        }
        if !spec_proto.cni_plugin.is_empty() {
            let cni = spec_proto
                .cni_plugin
                .parse()
                .map_err(|e: String| Status::invalid_argument(e))?;
            spec.cni_plugin = cni;
        }
        if !spec_proto.service_proxy_mode.is_empty() {
            let mode = spec_proto
                .service_proxy_mode
                .parse()
                .map_err(|e: String| Status::invalid_argument(e))?;
            spec.service_proxy_mode = mode;
        }
        if !spec_proto.pod_cidr.is_empty() {
            spec.pod_cidr = spec_proto.pod_cidr;
        }
        if !spec_proto.service_cidr.is_empty() {
            spec.service_cidr = spec_proto.service_cidr;
        }

        // Validate CIDR syntax & non-overlap (supports custom 10.*.0.0/16 podCidrs)
        let pod_net = orchestra_common::parse_cidr(&spec.pod_cidr)
            .map_err(|e| Status::invalid_argument(format!("Invalid pod_cidr: {e}")))?;
        let svc_net = orchestra_common::parse_cidr(&spec.service_cidr)
            .map_err(|e| Status::invalid_argument(format!("Invalid service_cidr: {e}")))?;
        if !orchestra_common::cidrs_do_not_overlap(&pod_net, &svc_net) {
            return Err(Status::invalid_argument(format!(
                "pod_cidr ({}) and service_cidr ({}) overlap",
                spec.pod_cidr, spec.service_cidr
            )));
        }

        orchestra_network::CniCoordinator::validate_compatibility(
            spec.cni_plugin,
            spec.service_proxy_mode,
        )
        .map_err(Status::invalid_argument)?;

        let cluster_id = ClusterId::generate();
        let cluster = Cluster::new(cluster_id.clone(), spec);

        save_cluster(&self.state.db, &cluster)
            .await
            .map_err(|e| Status::internal(format!("Database error: {e}")))?;

        let _ = self.state.audit.log_action(
            "grpc-client",
            "cluster.create",
            &format!("cluster:{}", cluster.id),
            orchestra_security::AuditOutcome::Allowed,
            serde_json::json!({
                "name": cluster.spec.name,
                "kubernetes_version": cluster.spec.kubernetes_version,
            }),
        );

        Ok(Response::new(CreateClusterResponse {
            operation_id: format!("op-{}", uuid::Uuid::new_v4()),
            cluster: Some(cluster_to_proto_info(&cluster)),
        }))
    }

    async fn get_cluster(
        &self,
        request: Request<GetClusterRequest>,
    ) -> Result<Response<GetClusterResponse>, Status> {
        let name_or_id = request.into_inner().name_or_id;
        let cluster = resolve_cluster(&self.state.db, &name_or_id).await?;

        Ok(Response::new(GetClusterResponse {
            cluster: Some(cluster_to_proto_info(&cluster)),
        }))
    }

    async fn list_clusters(
        &self,
        _request: Request<ListClustersRequest>,
    ) -> Result<Response<ListClustersResponse>, Status> {
        let clusters = list_clusters(&self.state.db)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let cluster_infos = clusters.iter().map(cluster_to_proto_info).collect();

        Ok(Response::new(ListClustersResponse {
            clusters: cluster_infos,
        }))
    }

    async fn delete_cluster(
        &self,
        request: Request<DeleteClusterRequest>,
    ) -> Result<Response<DeleteClusterResponse>, Status> {
        let name_or_id = request.into_inner().name_or_id;
        let cluster = resolve_cluster(&self.state.db, &name_or_id).await?;

        let nodes = list_nodes(&self.state.db, &cluster.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        for node in nodes {
            if let Some(ref cid) = node.status.container_id {
                let _ = self.state.runtime.stop_node(cid, 10).await;
                if let Err(e) = self.state.runtime.delete_node(cid).await {
                    tracing::warn!(
                        cluster = %cluster.spec.name,
                        node = %node.name,
                        container_id = %cid,
                        error = %e,
                        "Failed to remove node container during cluster delete"
                    );
                }
            } else if let Err(e) = self.state.runtime.delete_node(&node.name).await {
                tracing::debug!(
                    cluster = %cluster.spec.name,
                    node = %node.name,
                    error = %e,
                    "No container removed by node name during cluster delete"
                );
            }
        }

        if let Err(e) = self
            .state
            .runtime
            .network_manager()
            .remove_cluster_network(&cluster.spec.name)
            .await
        {
            tracing::warn!(
                cluster = %cluster.spec.name,
                error = %e,
                "Failed to remove cluster Docker network during cluster delete"
            );
        }

        delete_cluster(&self.state.db, &cluster.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        if let Some(home) = std::env::var_os("HOME") {
            let kubeconfig = std::path::PathBuf::from(home)
                .join(".kube")
                .join(format!("orchestra-{}.conf", cluster.spec.name));
            if kubeconfig.exists() {
                let _ = std::fs::remove_file(&kubeconfig);
            }
        }

        let _ = self.state.audit.log_action(
            "grpc-client",
            "cluster.delete",
            &format!("cluster:{}", cluster.id),
            orchestra_security::AuditOutcome::Allowed,
            serde_json::json!({"name": cluster.spec.name}),
        );

        Ok(Response::new(DeleteClusterResponse {
            operation_id: format!("op-del-{}", uuid::Uuid::new_v4()),
            success: true,
        }))
    }

    async fn start_cluster(
        &self,
        request: Request<StartClusterRequest>,
    ) -> Result<Response<StartClusterResponse>, Status> {
        let name_or_id = request.into_inner().name_or_id;
        let mut cluster = resolve_cluster(&self.state.db, &name_or_id).await?;
        let nodes = list_nodes(&self.state.db, &cluster.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        for mut node in nodes {
            if let Some(ref cid) = node.status.container_id {
                self.state.runtime.start_node(cid).await.map_err(|e| {
                    Status::internal(format!("Failed to start node {}: {e}", node.name))
                })?;
                node.status.state = NodeState::Ready;
                save_node(&self.state.db, &node)
                    .await
                    .map_err(|e| Status::internal(e.to_string()))?;
            }
        }

        cluster.status.state = ClusterState::Running;
        save_cluster(&self.state.db, &cluster)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let _ = self.state.audit.log_action(
            "grpc-client",
            "cluster.start",
            &format!("cluster:{}", cluster.id),
            orchestra_security::AuditOutcome::Allowed,
            serde_json::json!({"name": cluster.spec.name}),
        );

        Ok(Response::new(StartClusterResponse {
            operation_id: format!("op-start-{}", uuid::Uuid::new_v4()),
            success: true,
        }))
    }

    async fn stop_cluster(
        &self,
        request: Request<StopClusterRequest>,
    ) -> Result<Response<StopClusterResponse>, Status> {
        let name_or_id = request.into_inner().name_or_id;
        let mut cluster = resolve_cluster(&self.state.db, &name_or_id).await?;
        let nodes = list_nodes(&self.state.db, &cluster.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        for mut node in nodes {
            if let Some(ref cid) = node.status.container_id {
                self.state.runtime.stop_node(cid, 30).await.map_err(|e| {
                    Status::internal(format!("Failed to stop node {}: {e}", node.name))
                })?;
                node.status.state = NodeState::Stopped;
                save_node(&self.state.db, &node)
                    .await
                    .map_err(|e| Status::internal(e.to_string()))?;
            }
        }

        cluster.status.state = ClusterState::Stopped;
        save_cluster(&self.state.db, &cluster)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let _ = self.state.audit.log_action(
            "grpc-client",
            "cluster.stop",
            &format!("cluster:{}", cluster.id),
            orchestra_security::AuditOutcome::Allowed,
            serde_json::json!({"name": cluster.spec.name}),
        );

        Ok(Response::new(StopClusterResponse {
            operation_id: format!("op-stop-{}", uuid::Uuid::new_v4()),
            success: true,
        }))
    }
}

#[tonic::async_trait]
impl NodeService for GrpcServer {
    async fn add_node(
        &self,
        request: Request<AddNodeRequest>,
    ) -> Result<Response<AddNodeResponse>, Status> {
        let req = request.into_inner();
        let role = parse_node_role(&req.role)?;
        let cluster = resolve_cluster(&self.state.db, &req.cluster_name).await?;
        let existing = list_nodes(&self.state.db, &cluster.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let node_name = next_node_name(&cluster.spec.name, role, &existing);
        let mut node = Node::new(NodeId::generate(), cluster.id.clone(), &node_name, role);

        let container_id = self
            .state
            .runtime
            .create_node(&cluster, &node)
            .await
            .map_err(|e| Status::internal(format!("Failed to create node container: {e}")))?;
        node.status.container_id = Some(container_id.clone());

        self.state
            .runtime
            .start_node(&container_id)
            .await
            .map_err(|e| Status::internal(format!("Failed to start node container: {e}")))?;

        if let Ok(info) = self.state.runtime.inspect_node(&container_id).await {
            node.status.internal_ip = info.ip_address;
        }
        node.status.state = NodeState::Ready;

        save_node(&self.state.db, &node)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let _ = self.state.audit.log_action(
            "grpc-client",
            "node.add",
            &format!("node:{}", node.id),
            orchestra_security::AuditOutcome::Allowed,
            serde_json::json!({
                "cluster": cluster.spec.name,
                "name": node.name,
                "role": node.role.to_string(),
            }),
        );

        Ok(Response::new(AddNodeResponse {
            operation_id: format!("op-node-add-{}", uuid::Uuid::new_v4()),
            node: Some(node_to_proto_info(&node)),
        }))
    }

    async fn remove_node(
        &self,
        request: Request<RemoveNodeRequest>,
    ) -> Result<Response<RemoveNodeResponse>, Status> {
        let req = request.into_inner();
        let cluster = resolve_cluster(&self.state.db, &req.cluster_name).await?;
        let nodes = list_nodes(&self.state.db, &cluster.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let node = nodes
            .into_iter()
            .find(|n| n.name == req.node_name_or_id || n.id.to_string() == req.node_name_or_id)
            .ok_or_else(|| {
                Status::not_found(format!(
                    "Node '{}' not found in cluster '{}'",
                    req.node_name_or_id, cluster.spec.name
                ))
            })?;

        if let Some(ref cid) = node.status.container_id {
            let _ = self.state.runtime.stop_node(cid, 15).await;
            self.state
                .runtime
                .delete_node(cid)
                .await
                .map_err(|e| Status::internal(format!("Failed to delete node container: {e}")))?;
        }

        delete_node(&self.state.db, &node.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let _ = self.state.audit.log_action(
            "grpc-client",
            "node.remove",
            &format!("node:{}", node.id),
            orchestra_security::AuditOutcome::Allowed,
            serde_json::json!({
                "cluster": cluster.spec.name,
                "name": node.name,
            }),
        );

        Ok(Response::new(RemoveNodeResponse {
            operation_id: format!("op-node-rm-{}", uuid::Uuid::new_v4()),
            success: true,
        }))
    }

    async fn list_nodes(
        &self,
        request: Request<ListNodesRequest>,
    ) -> Result<Response<ListNodesResponse>, Status> {
        let req = request.into_inner();
        let cluster = resolve_cluster(&self.state.db, &req.cluster_name).await?;

        let nodes = list_nodes(&self.state.db, &cluster.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let node_infos = nodes.iter().map(node_to_proto_info).collect();

        Ok(Response::new(ListNodesResponse { nodes: node_infos }))
    }
}

#[tonic::async_trait]
impl NetworkService for GrpcServer {
    async fn get_network_status(
        &self,
        request: Request<GetNetworkStatusRequest>,
    ) -> Result<Response<GetNetworkStatusResponse>, Status> {
        let cluster_name = request.into_inner().cluster_name;
        let cluster = get_cluster_by_name(&self.state.db, &cluster_name)
            .await
            .map_err(|e| Status::internal(e.to_string()))?
            .ok_or_else(|| Status::not_found(format!("Cluster '{cluster_name}' not found")))?;

        Ok(Response::new(GetNetworkStatusResponse {
            network_mode: cluster.spec.network_mode.to_string(),
            cni_plugin: cluster.spec.cni_plugin.to_string(),
            service_proxy_mode: cluster.spec.service_proxy_mode.to_string(),
            pod_cidr: cluster.spec.pod_cidr,
            service_cidr: cluster.spec.service_cidr,
            interfaces: Vec::new(),
        }))
    }
}

#[tonic::async_trait]
impl EbpfService for GrpcServer {
    async fn get_ebpf_status(
        &self,
        _request: Request<GetEbpfStatusRequest>,
    ) -> Result<Response<GetEbpfStatusResponse>, Status> {
        let progs_guard = self.state.dataplane.programs();
        let progs = progs_guard
            .read()
            .map_err(|_| Status::internal("eBPF program lock poisoned"))?;
        let programs = progs
            .list()
            .iter()
            .map(|p| EbpfProgramInfo {
                name: p.name.clone(),
                program_type: format!("{:?}", p.program_type),
                attach_point: p.target_interface.clone(),
                is_loaded: p.is_loaded,
            })
            .collect::<Vec<_>>();
        let is_active = self.state.dataplane.links().active_count() > 0 || !programs.is_empty();

        Ok(Response::new(GetEbpfStatusResponse {
            is_active,
            programs,
            maps: Vec::new(),
        }))
    }

    async fn enable_ebpf(
        &self,
        request: Request<EnableEbpfRequest>,
    ) -> Result<Response<EnableEbpfResponse>, Status> {
        let req = request.into_inner();
        let iface = if req.interface.is_empty() {
            orchestra_common::constants::DEFAULT_BRIDGE_NAME.to_string()
        } else {
            req.interface
        };
        self.state
            .dataplane
            .attach_to_bridge(&iface)
            .map_err(|e| Status::internal(format!("Failed to enable eBPF on '{iface}': {e}")))?;

        Ok(Response::new(EnableEbpfResponse {
            success: true,
            message: format!("eBPF dataplane enabled on interface '{iface}'"),
        }))
    }
}

#[tonic::async_trait]
impl MeshService for GrpcServer {
    async fn enable_mesh(
        &self,
        _request: Request<EnableMeshRequest>,
    ) -> Result<Response<MeshOperationResponse>, Status> {
        let mut mesh = self.state.mesh.write().await;
        mesh.enable();
        Ok(Response::new(MeshOperationResponse {
            success: true,
            message: "Orchestra Mesh enabled".to_string(),
        }))
    }

    async fn disable_mesh(
        &self,
        _request: Request<DisableMeshRequest>,
    ) -> Result<Response<MeshOperationResponse>, Status> {
        let mut mesh = self.state.mesh.write().await;
        mesh.disable();
        Ok(Response::new(MeshOperationResponse {
            success: true,
            message: "Orchestra Mesh disabled".to_string(),
        }))
    }

    async fn init_mesh(
        &self,
        _request: Request<InitMeshRequest>,
    ) -> Result<Response<MeshOperationResponse>, Status> {
        let mut mesh = self.state.mesh.write().await;
        mesh.init()
            .map_err(|e| Status::failed_precondition(e.to_string()))?;
        Ok(Response::new(MeshOperationResponse {
            success: true,
            message: "Orchestra Mesh initialized".to_string(),
        }))
    }

    async fn join_cluster(
        &self,
        request: Request<JoinClusterRequest>,
    ) -> Result<Response<MeshOperationResponse>, Status> {
        let cluster_name = request.into_inner().cluster_name;
        let cluster = resolve_cluster(&self.state.db, &cluster_name).await?;
        let nodes = list_nodes(&self.state.db, &cluster.id)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;

        let gateway_ip = nodes
            .iter()
            .find_map(|n| n.status.internal_ip)
            .unwrap_or(std::net::Ipv4Addr::LOCALHOST);

        let pod_cidr = cluster
            .spec
            .pod_cidr
            .parse()
            .unwrap_or_else(|_| "10.244.0.0/16".parse().unwrap());
        let service_cidr = cluster
            .spec
            .service_cidr
            .parse()
            .unwrap_or_else(|_| "10.96.0.0/12".parse().unwrap());

        let mut mesh = self.state.mesh.write().await;
        mesh.join_cluster(
            &cluster.spec.name,
            cluster.spec.cni_plugin,
            pod_cidr,
            service_cidr,
            std::net::IpAddr::V4(gateway_ip),
            51820,
        )
        .map_err(|e| Status::failed_precondition(e.to_string()))?;

        let _ = self.state.audit.log_action(
            "grpc-client",
            "mesh.join",
            &format!("cluster:{}", cluster.spec.name),
            orchestra_security::AuditOutcome::Allowed,
            serde_json::json!({"cni": format!("{:?}", cluster.spec.cni_plugin)}),
        );

        Ok(Response::new(MeshOperationResponse {
            success: true,
            message: format!("Cluster '{}' joined Orchestra Mesh", cluster.spec.name),
        }))
    }

    async fn de_join_cluster(
        &self,
        request: Request<DeJoinClusterRequest>,
    ) -> Result<Response<MeshOperationResponse>, Status> {
        let cluster_name = request.into_inner().cluster_name;
        let mut mesh = self.state.mesh.write().await;
        mesh.dejoin_cluster(&cluster_name)
            .map_err(|e| Status::not_found(e.to_string()))?;

        let _ = self.state.audit.log_action(
            "grpc-client",
            "mesh.dejoin",
            &format!("cluster:{cluster_name}"),
            orchestra_security::AuditOutcome::Allowed,
            serde_json::json!({}),
        );

        Ok(Response::new(MeshOperationResponse {
            success: true,
            message: format!("Cluster '{}' removed from Orchestra Mesh", cluster_name),
        }))
    }

    async fn get_mesh_status(
        &self,
        _request: Request<GetMeshStatusRequest>,
    ) -> Result<Response<GetMeshStatusResponse>, Status> {
        let mesh = self.state.mesh.read().await;
        let summary = mesh.status();
        let clusters = mesh
            .registry
            .list()
            .into_iter()
            .map(|c| MeshClusterSummary {
                name: c.name.clone(),
                cni: format!("{:?}", c.cni).to_lowercase(),
                pod_cidr: c.pod_cidr.to_string(),
                status: c.status.to_string(),
            })
            .collect();

        Ok(Response::new(GetMeshStatusResponse {
            enabled: summary.enabled,
            initialized: summary.initialized,
            cluster_count: summary.cluster_count as u32,
            service_count: summary.service_count as u32,
            tunnel_count: summary.tunnel_count as u32,
            route_count: summary.route_count as u32,
            clusters,
        }))
    }

    async fn list_mesh_services(
        &self,
        _request: Request<ListMeshServicesRequest>,
    ) -> Result<Response<ListMeshServicesResponse>, Status> {
        let mesh = self.state.mesh.read().await;
        let services = mesh
            .list_services()
            .into_iter()
            .map(|s| {
                let mut clusters: Vec<String> = s.exported_by.iter().cloned().collect();
                clusters.sort();
                MeshServiceInfo {
                    name: s.name.clone(),
                    namespace: s.namespace.clone(),
                    fqdn: s.fqdn.clone(),
                    clusters,
                    endpoint_count: s.endpoints.len() as u32,
                }
            })
            .collect();

        Ok(Response::new(ListMeshServicesResponse { services }))
    }

    async fn list_mesh_routes(
        &self,
        _request: Request<ListMeshRoutesRequest>,
    ) -> Result<Response<ListMeshRoutesResponse>, Status> {
        let mesh = self.state.mesh.read().await;
        let routes = mesh
            .list_routes()
            .iter()
            .map(|r| MeshRouteInfo {
                source_cluster: r.source_cluster.clone(),
                target_cluster: r.target_cluster.clone(),
                destination_cidr: r.destination_cidr.to_string(),
                next_hop: r.next_hop.to_string(),
                cni_target: format!("{:?}", r.cni_target).to_lowercase(),
            })
            .collect();

        Ok(Response::new(ListMeshRoutesResponse { routes }))
    }

    async fn get_mesh_connectivity(
        &self,
        _request: Request<GetMeshConnectivityRequest>,
    ) -> Result<Response<GetMeshConnectivityResponse>, Status> {
        let mesh = self.state.mesh.read().await;
        let links = mesh
            .list_connectivity()
            .into_iter()
            .map(|l| MeshConnectivityInfo {
                source_cluster: l.source_cluster.clone(),
                target_cluster: l.target_cluster.clone(),
                connected: l.connected,
                rtt_ms: l.rtt_ms,
            })
            .collect();

        Ok(Response::new(GetMeshConnectivityResponse { links }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_node_role() {
        assert_eq!(parse_node_role("").unwrap(), NodeRole::Worker);
        assert_eq!(parse_node_role("worker").unwrap(), NodeRole::Worker);
        assert_eq!(
            parse_node_role("control-plane").unwrap(),
            NodeRole::ControlPlane
        );
        assert_eq!(parse_node_role("cp").unwrap(), NodeRole::ControlPlane);
        assert!(parse_node_role("unknown").is_err());
    }

    #[test]
    fn test_next_node_name_avoids_collisions() {
        let cid = ClusterId::generate();
        let existing = vec![
            Node::new(
                NodeId::generate(),
                cid.clone(),
                "dev-worker-0",
                NodeRole::Worker,
            ),
            Node::new(NodeId::generate(), cid, "dev-worker-2", NodeRole::Worker),
        ];
        assert_eq!(
            next_node_name("dev", NodeRole::Worker, &existing),
            "dev-worker-1"
        );
        assert_eq!(
            next_node_name("dev", NodeRole::ControlPlane, &existing),
            "dev-cp-0"
        );
    }

    #[test]
    fn test_node_to_proto_info() {
        let cid = ClusterId::generate();
        let mut node = Node::new(
            NodeId::generate(),
            cid.clone(),
            "dev-worker-0",
            NodeRole::Worker,
        );
        node.status.container_id = Some("abc123".to_string());
        node.status.state = NodeState::Ready;
        let info = node_to_proto_info(&node);
        assert_eq!(info.cluster_id, cid.to_string());
        assert_eq!(info.name, "dev-worker-0");
        assert_eq!(info.role, "worker");
        assert_eq!(info.state, "Ready");
        assert_eq!(info.container_id, "abc123");
    }
}
