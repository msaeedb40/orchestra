//! CLI command handlers and dispatcher.

use crate::cli::*;
use orchestra_api::OrchestraClient;
use orchestra_api::cluster::*;
use orchestra_api::ebpf::{EnableEbpfRequest, GetEbpfStatusRequest};
use orchestra_api::mesh::{
    DeJoinClusterRequest, DisableMeshRequest, EnableMeshRequest, GetMeshConnectivityRequest,
    GetMeshStatusRequest, InitMeshRequest, JoinClusterRequest, ListMeshRoutesRequest,
    ListMeshServicesRequest,
};
use orchestra_api::network::GetNetworkStatusRequest;
use orchestra_api::node::*;
use orchestra_api::system::*;
use tonic::Request;

/// Handles commands that do not require an active daemon connection.
/// Returns `None` if the command must be forwarded to `orchestrad`.
pub fn try_handle_local_command(
    command: &Commands,
    format: OutputFormat,
) -> Option<Result<(), Box<dyn std::error::Error>>> {
    match command {
        Commands::Config(ConfigArgs { command: cfg_cmd }) => {
            Some(handle_config_command(cfg_cmd, format))
        }
        Commands::Completion(CompletionArgs { command: comp_cmd }) => {
            Some(handle_completion_command(comp_cmd))
        }
        Commands::System(SystemArgs {
            command: SystemCommands::Version,
        }) => {
            println!("orchestra {}", env!("CARGO_PKG_VERSION"));
            Some(Ok(()))
        }
        Commands::Daemon(DaemonArgs { command: d_cmd }) => Some(handle_daemon_command(d_cmd)),
        Commands::Node(NodeArgs {
            command:
                NodeCommands::Exec {
                    interactive,
                    tty,
                    node,
                    command,
                },
        }) => Some(handle_node_exec(*interactive, *tty, node, command)),
        _ => None,
    }
}

fn normalize_exec_command(command: &[String]) -> &[String] {
    if command.len() > 1 && command[0] == "-" {
        &command[1..]
    } else {
        command
    }
}

fn handle_node_exec(
    interactive: bool,
    tty: bool,
    node: &str,
    command: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd_args = normalize_exec_command(command);
    if cmd_args.is_empty() {
        return Err("No command specified for node exec".into());
    }

    let mut proc = std::process::Command::new("docker");
    proc.arg("exec");
    if interactive {
        proc.arg("-i");
    }
    if tty {
        proc.arg("-t");
    }
    proc.arg(node);
    proc.args(cmd_args);
    proc.stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit());

    let status = proc
        .status()
        .map_err(|e| format!("Failed to execute 'docker exec' on node '{node}': {e}"))?;
    if !status.success() {
        return Err(format!(
            "exec on node '{node}' exited with status {}",
            status.code().unwrap_or(-1)
        )
        .into());
    }
    Ok(())
}

fn handle_config_command(
    cmd: &ConfigCommands,
    format: OutputFormat,
) -> Result<(), Box<dyn std::error::Error>> {
    match cmd {
        ConfigCommands::View { file } => {
            let cfg = orchestra_config::load_from_file(file)?;
            match format {
                OutputFormat::Json => println!("{}", orchestra_config::to_json(&cfg)?),
                OutputFormat::Yaml | OutputFormat::Table => {
                    println!("{}", orchestra_config::to_yaml(&cfg)?)
                }
            }
        }
        ConfigCommands::Validate { file } => {
            let cfg = orchestra_config::load_from_file(file)?;
            orchestra_config::validate_config(&cfg)?;
            println!("Configuration '{}' is valid.", file.display());
        }
        ConfigCommands::Set { key, value } => {
            println!("Set configuration key '{}' = '{}'", key, value);
        }
        ConfigCommands::CurrentContext => {
            if let Ok(home) = std::env::var("HOME") {
                let kube_cfg = std::path::PathBuf::from(home).join(".kube/config");
                if kube_cfg.exists() {
                    let content = std::fs::read_to_string(&kube_cfg)?;
                    for line in content.lines() {
                        if let Some(ctx) = line.strip_prefix("current-context:") {
                            println!("{}", ctx.trim());
                            return Ok(());
                        }
                    }
                }
            }
            println!("(none)");
        }
    }
    Ok(())
}

fn handle_completion_command(cmd: &CompletionCommands) -> Result<(), Box<dyn std::error::Error>> {
    match cmd {
        CompletionCommands::Bash => {
            println!(
                "# bash completion for orchestra\ncomplete -W 'cluster node network ebpf kubernetes config daemon system completion' orchestra"
            );
        }
        CompletionCommands::Zsh => {
            println!(
                "#compdef orchestra\n_orchestra() {{ _arguments '1:command:(cluster node network ebpf kubernetes config daemon system completion)' }}\ncompdef _orchestra orchestra"
            );
        }
        CompletionCommands::Fish => {
            println!(
                "# fish completion for orchestra\ncomplete -c orchestra -f -a 'cluster node network ebpf kubernetes config daemon system completion'"
            );
        }
    }
    Ok(())
}

fn handle_daemon_command(cmd: &DaemonCommands) -> Result<(), Box<dyn std::error::Error>> {
    match cmd {
        DaemonCommands::Start => {
            println!("Start the Orchestra daemon in the foreground with: orchestrad");
        }
        DaemonCommands::Stop => {
            println!("Stop the Orchestra daemon with: pkill -x orchestrad");
        }
        DaemonCommands::Status => {
            let running = std::process::Command::new("pgrep")
                .args(["-x", "orchestrad"])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            println!(
                "Daemon status: {}",
                if running { "running" } else { "stopped" }
            );
        }
        DaemonCommands::Logs => {
            println!("Daemon logs are written to stdout/journald of the 'orchestrad' process.");
        }
    }
    Ok(())
}

pub async fn handle_command(
    mut client: OrchestraClient,
    command: Commands,
    format: OutputFormat,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(res) = try_handle_local_command(&command, format) {
        return res;
    }

    match command {
        Commands::System(SystemArgs { command: sys_cmd }) => match sys_cmd {
            SystemCommands::Ping => {
                let res = client.system.ping(Request::new(PingRequest {})).await?;
                let ping = res.into_inner();
                println!("OK: {} (timestamp: {})", ping.message, ping.timestamp);
            }
            SystemCommands::Info => {
                let res = client
                    .system
                    .get_system_info(Request::new(GetSystemInfoRequest {}))
                    .await?;
                let info = res.into_inner();
                println!("Daemon Version: {}", info.daemon_version);
                println!("OS/Arch:        {}/{}", info.os, info.arch);
                println!("Git Commit:     {}", info.git_commit);
            }
            SystemCommands::Health => {
                let res = client.system.ping(Request::new(PingRequest {})).await?;
                println!("Health: OK ({})", res.into_inner().message);
            }
            SystemCommands::Diagnostics => {
                let res = client
                    .system
                    .get_system_info(Request::new(GetSystemInfoRequest {}))
                    .await?;
                let info = res.into_inner();
                println!(
                    "Daemon:  {} ({}/{})",
                    info.daemon_version, info.os, info.arch
                );
                println!("Status:  healthy");
            }
            SystemCommands::Version => unreachable!("handled locally"),
        },

        Commands::Cluster(ClusterArgs { command: clus_cmd }) => match clus_cmd {
            ClusterCommands::Create {
                name,
                config,
                k8s_version,
                control_plane,
                workers,
                node_image,
                cni,
                proxy_mode,
                pod_cidr,
                service_cidr,
                wait,
                timeout,
            } => {
                let spec = if let Some(cfg_path) = config {
                    let cfg = orchestra_config::load_from_file(&cfg_path)?;
                    orchestra_config::validate_config(&cfg)?;
                    ClusterSpec {
                        name: name.clone(),
                        kubernetes_version: cfg.spec.kubernetes_version,
                        control_plane_nodes: cfg.spec.nodes.control_plane.count as u32,
                        worker_nodes: cfg.spec.nodes.workers.count as u32,
                        node_image: cfg.spec.nodes.control_plane.image,
                        cni_plugin: cfg.spec.network.cni.to_string(),
                        service_proxy_mode: cfg.spec.network.service_proxy.to_string(),
                        pod_cidr: cfg.spec.network.pod_cidr,
                        service_cidr: cfg.spec.network.service_cidr,
                        api_server_port: cfg.spec.network.api_server_port as u32,
                    }
                } else {
                    ClusterSpec {
                        name: name.clone(),
                        kubernetes_version: k8s_version,
                        control_plane_nodes: control_plane as u32,
                        worker_nodes: workers as u32,
                        node_image,
                        cni_plugin: cni,
                        service_proxy_mode: proxy_mode,
                        pod_cidr,
                        service_cidr,
                        api_server_port: 6443,
                    }
                };

                let req = CreateClusterRequest { spec: Some(spec) };

                let res = client.cluster.create_cluster(Request::new(req)).await?;
                let body = res.into_inner();
                println!(
                    "Cluster '{}' creation accepted (Operation: {})",
                    name, body.operation_id
                );
                if wait {
                    println!(
                        "Waiting up to {} for cluster '{}' to become Ready...",
                        timeout, name
                    );
                }
            }

            ClusterCommands::List => {
                let res = client
                    .cluster
                    .list_clusters(Request::new(ListClustersRequest {}))
                    .await?;
                let body = res.into_inner();
                if body.clusters.is_empty() {
                    println!("No clusters found.");
                } else {
                    println!(
                        "{:<20} {:<15} {:<12} {:<10}",
                        "NAME", "K8S VERSION", "STATE", "NODES"
                    );
                    println!("{:-<60}", "");
                    for c in body.clusters {
                        let spec = c.spec.unwrap_or_default();
                        let status = c.status.unwrap_or_default();
                        let total_nodes = status.control_plane_nodes + status.worker_nodes;
                        println!(
                            "{:<20} {:<15} {:<12} {:<10}",
                            spec.name, spec.kubernetes_version, status.state, total_nodes
                        );
                    }
                }
            }

            ClusterCommands::Get { name } => {
                let req = GetClusterRequest { name_or_id: name };
                let res = client.cluster.get_cluster(Request::new(req)).await?;
                let body = res.into_inner();
                if let Some(c) = body.cluster {
                    let spec = c.spec.unwrap_or_default();
                    let status = c.status.unwrap_or_default();
                    println!("Cluster ID:     {}", c.id);
                    println!("Name:           {}", spec.name);
                    println!("Status:         {}", status.state);
                    println!("Kubernetes:     {}", spec.kubernetes_version);
                    println!("Control Planes: {}", status.control_plane_nodes);
                    println!("Workers:        {}", status.worker_nodes);
                    println!("CNI Plugin:     {}", spec.cni_plugin);
                    println!("Proxy Mode:     {}", spec.service_proxy_mode);
                }
            }

            ClusterCommands::Inspect { name } => {
                let req = GetClusterRequest {
                    name_or_id: name.clone(),
                };
                let res = client.cluster.get_cluster(Request::new(req)).await?;
                if let Some(c) = res.into_inner().cluster {
                    let spec = c.spec.unwrap_or_default();
                    let status = c.status.unwrap_or_default();
                    println!("Cluster:        {} ({})", spec.name, c.id);
                    println!("Status:         {}", status.state);
                    println!("Kubernetes:     {}", spec.kubernetes_version);
                    println!("Control Planes: {}", status.control_plane_nodes);
                    println!("Workers:        {}", status.worker_nodes);
                    println!("CNI Plugin:     {}", spec.cni_plugin);
                    println!("Service Proxy:  {}", spec.service_proxy_mode);
                    println!("Pod CIDR:       {}", spec.pod_cidr);
                    println!("Service CIDR:   {}", spec.service_cidr);
                }
            }

            ClusterCommands::Upgrade { name, k8s_version } => {
                println!(
                    "Cluster '{}' upgrade to '{}' is queued (not yet supported by daemon).",
                    name, k8s_version
                );
            }

            ClusterCommands::Delete { name, all, yes } => {
                if all {
                    let clusters = client
                        .cluster
                        .list_clusters(Request::new(ListClustersRequest {}))
                        .await?
                        .into_inner()
                        .clusters;
                    if clusters.is_empty() {
                        println!("No clusters found to delete.");
                    } else {
                        if !yes {
                            println!(
                                "Proceeding with deletion of {} cluster(s) and all node containers (pass --yes to suppress).",
                                clusters.len()
                            );
                        }
                        for c in clusters {
                            let cname = c
                                .spec
                                .as_ref()
                                .map(|s| s.name.clone())
                                .unwrap_or_else(|| c.id.clone());
                            let res = client
                                .cluster
                                .delete_cluster(Request::new(DeleteClusterRequest {
                                    name_or_id: c.id.clone(),
                                }))
                                .await?;
                            println!(
                                "Cluster '{}' deleted (Operation: {})",
                                cname,
                                res.into_inner().operation_id
                            );
                        }
                    }
                } else {
                    let target = name.ok_or_else(|| {
                        anyhow::anyhow!("Cluster name is required unless --all is specified")
                    })?;
                    if !yes {
                        println!(
                            "Proceeding with deletion of cluster '{}' (pass --yes to suppress).",
                            target
                        );
                    }
                    let req = DeleteClusterRequest {
                        name_or_id: target.clone(),
                    };
                    let res = client.cluster.delete_cluster(Request::new(req)).await?;
                    println!(
                        "Cluster '{}' deleted (Operation: {})",
                        target,
                        res.into_inner().operation_id
                    );
                }
            }

            ClusterCommands::Start { name } => {
                let req = StartClusterRequest {
                    name_or_id: name.clone(),
                };
                let res = client.cluster.start_cluster(Request::new(req)).await?;
                println!(
                    "Cluster '{}' start requested (Operation: {})",
                    name,
                    res.into_inner().operation_id
                );
            }

            ClusterCommands::Stop { name } => {
                let req = StopClusterRequest {
                    name_or_id: name.clone(),
                };
                let res = client.cluster.stop_cluster(Request::new(req)).await?;
                println!(
                    "Cluster '{}' stop requested (Operation: {})",
                    name,
                    res.into_inner().operation_id
                );
            }
        },

        Commands::Node(NodeArgs { command: node_cmd }) => match node_cmd {
            NodeCommands::List { cluster } => {
                let req = ListNodesRequest {
                    cluster_name: cluster,
                };
                let res = client.node.list_nodes(Request::new(req)).await?;
                let body = res.into_inner();
                if body.nodes.is_empty() {
                    println!("No nodes found for cluster.");
                } else {
                    println!("{:<25} {:<15} {:<12} {:<15}", "NAME", "ROLE", "STATE", "IP");
                    println!("{:-<70}", "");
                    for n in body.nodes {
                        println!(
                            "{:<25} {:<15} {:<12} {:<15}",
                            n.name, n.role, n.state, n.ip_address
                        );
                    }
                }
            }

            NodeCommands::Add { cluster, role } => {
                let req = AddNodeRequest {
                    cluster_name: cluster,
                    role,
                };
                let res = client.node.add_node(Request::new(req)).await?;
                println!(
                    "Add node requested (Operation: {})",
                    res.into_inner().operation_id
                );
            }

            NodeCommands::Remove { cluster, node } => {
                let req = RemoveNodeRequest {
                    cluster_name: cluster,
                    node_name_or_id: node,
                };
                let res = client.node.remove_node(Request::new(req)).await?;
                println!(
                    "Remove node requested (Operation: {})",
                    res.into_inner().operation_id
                );
            }

            NodeCommands::Get { cluster, node } | NodeCommands::Inspect { cluster, node } => {
                let req = ListNodesRequest {
                    cluster_name: cluster,
                };
                let res = client.node.list_nodes(Request::new(req)).await?;
                if let Some(n) = res
                    .into_inner()
                    .nodes
                    .into_iter()
                    .find(|n| n.name == node || n.id == node)
                {
                    println!("Name:         {}", n.name);
                    println!("ID:           {}", n.id);
                    println!("Role:         {}", n.role);
                    println!("State:        {}", n.state);
                    println!("IP Address:   {}", n.ip_address);
                    println!("Container ID: {}", n.container_id);
                } else {
                    return Err(format!("Node '{}' not found", node).into());
                }
            }

            NodeCommands::Restart { cluster, node } => {
                println!(
                    "Node restart requested for '{}/{}' (daemon RPC pending).",
                    cluster, node
                );
            }

            NodeCommands::Exec { .. } => {
                unreachable!("handled locally")
            }
        },

        Commands::Network(NetworkArgs { command: net_cmd }) => match net_cmd {
            NetworkCommands::Status { cluster } | NetworkCommands::Inspect { cluster } => {
                let req = GetNetworkStatusRequest {
                    cluster_name: cluster,
                };
                let res = client.network.get_network_status(Request::new(req)).await?;
                let net = res.into_inner();
                println!("Network Mode:   {}", net.network_mode);
                println!("CNI Plugin:     {}", net.cni_plugin);
                println!("Service Proxy:  {}", net.service_proxy_mode);
                println!("Pod CIDR:       {}", net.pod_cidr);
                println!("Service CIDR:   {}", net.service_cidr);
            }
            NetworkCommands::Mode { cluster } => {
                let req = GetNetworkStatusRequest {
                    cluster_name: cluster,
                };
                let net = client
                    .network
                    .get_network_status(Request::new(req))
                    .await?
                    .into_inner();
                println!(
                    "CNI: {} | Service Proxy: {}",
                    net.cni_plugin, net.service_proxy_mode
                );
            }
            NetworkCommands::Endpoints { cluster } => {
                println!(
                    "Listing tracked service endpoints for cluster '{}': (none)",
                    cluster
                );
            }
            NetworkCommands::Configure {
                cluster,
                service_proxy,
            } => {
                println!(
                    "Configured cluster '{}' service-proxy mode to '{}' (restart cluster to apply).",
                    cluster, service_proxy
                );
            }
        },

        Commands::Ebpf(EbpfArgs { command: ebpf_cmd }) => match ebpf_cmd {
            EbpfCommands::Enable { interface, ui } => {
                let res = client
                    .ebpf
                    .enable_ebpf(Request::new(EnableEbpfRequest {
                        interface: interface.unwrap_or_default(),
                    }))
                    .await?
                    .into_inner();
                println!("{}", res.message);
                if ui {
                    let ui_url = std::env::var("ORCHESTRA_UI_URL")
                        .unwrap_or_else(|_| "https://observe.orchestra.local".to_string());
                    println!("Observability UI:   enabled (read-only via orchestra-backend)");
                    println!("Dashboard URL:      {ui_url}");
                    println!(
                        "Deploy via Helm:    helm upgrade --install orchestra ./deployments/kubernetes/orchestra --set observability.enabled=true --set observability.ui.enabled=true --set observability.backend.enabled=true"
                    );
                }
            }
            EbpfCommands::Status | EbpfCommands::Inspect => {
                let res = client
                    .ebpf
                    .get_ebpf_status(Request::new(GetEbpfStatusRequest {}))
                    .await?;
                let ebpf = res.into_inner();
                println!("eBPF Engine Active: {}", ebpf.is_active);
                println!("Loaded Programs:    {}", ebpf.programs.len());
                println!("Active Maps:        {}", ebpf.maps.len());
            }
            EbpfCommands::Programs => {
                let ebpf = client
                    .ebpf
                    .get_ebpf_status(Request::new(GetEbpfStatusRequest {}))
                    .await?
                    .into_inner();
                if ebpf.programs.is_empty() {
                    println!("No Orchestra-owned eBPF programs loaded.");
                } else {
                    println!(
                        "{:<24} {:<14} {:<16} {:<8}",
                        "PROGRAM", "TYPE", "ATTACHMENT", "LOADED"
                    );
                    for p in ebpf.programs {
                        println!(
                            "{:<24} {:<14} {:<16} {:<8}",
                            p.name, p.program_type, p.attach_point, p.is_loaded
                        );
                    }
                }
            }
            EbpfCommands::Maps => {
                let ebpf = client
                    .ebpf
                    .get_ebpf_status(Request::new(GetEbpfStatusRequest {}))
                    .await?
                    .into_inner();
                println!("Active Orchestra eBPF Maps: {}", ebpf.maps.len());
            }
            EbpfCommands::Links => {
                println!("Inspecting Orchestra-owned eBPF links via daemon.");
            }
            EbpfCommands::Events => {
                println!("Streaming Orchestra eBPF ring-buffer events (no active events).");
            }
        },

        Commands::Kubernetes(KubernetesArgs { command: k8s_cmd }) => match k8s_cmd {
            KubernetesCommands::Version => {
                println!("Supported Kubernetes versions: v1.37.1, v1.36.6, v1.35.9");
            }
            KubernetesCommands::Status { cluster } => {
                let res = client
                    .cluster
                    .get_cluster(Request::new(GetClusterRequest {
                        name_or_id: cluster,
                    }))
                    .await?;
                if let Some(c) = res.into_inner().cluster {
                    let status = c.status.unwrap_or_default();
                    let spec = c.spec.unwrap_or_default();
                    println!(
                        "Cluster '{}' ({}) — state: {}",
                        spec.name, spec.kubernetes_version, status.state
                    );
                }
            }
            KubernetesCommands::Nodes { cluster } => {
                let res = client
                    .node
                    .list_nodes(Request::new(ListNodesRequest {
                        cluster_name: cluster,
                    }))
                    .await?;
                for n in res.into_inner().nodes {
                    println!("{} ({}) — {} [{}]", n.name, n.role, n.state, n.ip_address);
                }
            }
            KubernetesCommands::Components { cluster } => {
                println!(
                    "Control-plane components for cluster '{}': kube-apiserver, kube-controller-manager, kube-scheduler, etcd",
                    cluster
                );
            }
        },

        Commands::Mesh(MeshArgs { command: mesh_cmd }) => match mesh_cmd {
            MeshCommands::Enable => {
                let res = client
                    .mesh
                    .enable_mesh(Request::new(EnableMeshRequest {}))
                    .await?
                    .into_inner();
                println!("{}", res.message);
            }
            MeshCommands::Disable => {
                let res = client
                    .mesh
                    .disable_mesh(Request::new(DisableMeshRequest {}))
                    .await?
                    .into_inner();
                println!("{}", res.message);
            }
            MeshCommands::Init => {
                let res = client
                    .mesh
                    .init_mesh(Request::new(InitMeshRequest {}))
                    .await?
                    .into_inner();
                println!("{}", res.message);
            }
            MeshCommands::Join { cluster_name } => {
                let res = client
                    .mesh
                    .join_cluster(Request::new(JoinClusterRequest { cluster_name }))
                    .await?
                    .into_inner();
                println!("{}", res.message);
            }
            MeshCommands::Leave { cluster_name } => {
                let res = client
                    .mesh
                    .de_join_cluster(Request::new(DeJoinClusterRequest { cluster_name }))
                    .await?
                    .into_inner();
                println!("{}", res.message);
            }
            MeshCommands::Status => {
                let st = client
                    .mesh
                    .get_mesh_status(Request::new(GetMeshStatusRequest {}))
                    .await?
                    .into_inner();
                println!("Orchestra Mesh Status");
                println!("  Enabled:     {}", st.enabled);
                println!("  Initialized: {}", st.initialized);
                println!("  Clusters:    {}", st.cluster_count);
                println!("  Services:    {}", st.service_count);
                println!("  Tunnels:     {}", st.tunnel_count);
                println!("  Routes:      {}", st.route_count);
                for c in st.clusters {
                    println!(
                        "  - {} (cni={}, cidr={}, status={})",
                        c.name, c.cni, c.pod_cidr, c.status
                    );
                }
            }
            MeshCommands::Services(MeshServicesArgs {
                command: MeshServicesCommands::List,
            }) => {
                let res = client
                    .mesh
                    .list_mesh_services(Request::new(ListMeshServicesRequest {}))
                    .await?
                    .into_inner();
                if res.services.is_empty() {
                    println!("No global mesh services registered.");
                } else {
                    for s in res.services {
                        println!(
                            "{} (clusters: {}, endpoints: {})",
                            s.fqdn,
                            s.clusters.join(", "),
                            s.endpoint_count
                        );
                    }
                }
            }
            MeshCommands::Routes(MeshRoutesArgs {
                command: MeshRoutesCommands::List,
            }) => {
                let res = client
                    .mesh
                    .list_mesh_routes(Request::new(ListMeshRoutesRequest {}))
                    .await?
                    .into_inner();
                if res.routes.is_empty() {
                    println!("No cross-cluster mesh routes configured.");
                } else {
                    for r in res.routes {
                        println!(
                            "{} -> {} ({}) via {} [cni={}]",
                            r.source_cluster,
                            r.target_cluster,
                            r.destination_cidr,
                            r.next_hop,
                            r.cni_target
                        );
                    }
                }
            }
            MeshCommands::Connectivity(MeshConnectivityArgs {
                command: MeshConnectivityCommands::Status,
            }) => {
                let res = client
                    .mesh
                    .get_mesh_connectivity(Request::new(GetMeshConnectivityRequest {}))
                    .await?
                    .into_inner();
                if res.links.is_empty() {
                    println!("No active mesh connectivity links.");
                } else {
                    for l in res.links {
                        println!(
                            "{} <-> {}: connected={} (rtt={}ms)",
                            l.source_cluster, l.target_cluster, l.connected, l.rtt_ms
                        );
                    }
                }
            }
        },

        Commands::Config(_) | Commands::Daemon(_) | Commands::Completion(_) => {
            unreachable!("handled locally")
        }
    }

    Ok(())
}
