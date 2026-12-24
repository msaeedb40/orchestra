//! Command-line argument parser definitions using Clap.

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "orchestra",
    author = "Orchestra Contributors",
    version,
    about = "High-performance Kubernetes cluster orchestrator powered by Rust & eBPF",
    long_about = None
)]
pub struct Cli {
    /// Daemon endpoint URL
    #[arg(global = true, long, default_value = "http://127.0.0.1:50051")]
    pub daemon_url: String,

    /// Output format
    #[arg(global = true, short, long, value_enum, default_value_t = OutputFormat::Table)]
    pub output: OutputFormat,

    /// Enable verbose diagnostics
    #[arg(global = true, short, long)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    Table,
    Json,
    Yaml,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Manage Kubernetes clusters
    #[command(visible_alias = "clusters")]
    Cluster(ClusterArgs),

    /// Manage Kubernetes nodes
    Node(NodeArgs),

    /// Manage and inspect cluster networking
    Network(NetworkArgs),

    /// Inspect and manage eBPF programs and maps
    Ebpf(EbpfArgs),

    /// Manage Orchestra Mesh multi-cluster networking
    Mesh(MeshArgs),

    /// Inspect Kubernetes cluster state and components
    Kubernetes(KubernetesArgs),

    /// Manage and validate Orchestra configuration files
    Config(ConfigArgs),

    /// Manage the Orchestra daemon lifecycle
    Daemon(DaemonArgs),

    /// Check daemon health and system information
    System(SystemArgs),

    /// Generate shell completion scripts
    Completion(CompletionArgs),
}

#[derive(Args, Debug)]
pub struct ClusterArgs {
    #[command(subcommand)]
    pub command: ClusterCommands,
}

#[derive(Subcommand, Debug)]
pub enum ClusterCommands {
    /// Create a new Kubernetes cluster
    Create {
        /// Name of the cluster
        name: String,

        /// Path to cluster config file (YAML)
        #[arg(short, long)]
        config: Option<PathBuf>,

        /// Kubernetes version (e.g. v1.37.1)
        #[arg(long, visible_alias = "kubernetes-version", default_value = "v1.37.1")]
        k8s_version: String,

        /// Number of control plane nodes
        #[arg(long, default_value_t = 1)]
        control_plane: usize,

        /// Number of worker nodes
        #[arg(long, default_value_t = 2)]
        workers: usize,

        /// Node container image
        #[arg(long, default_value = "orchestra-node:1.37.1")]
        node_image: String,

        /// CNI plugin (cilium, calico)
        #[arg(long, visible_alias = "network-plugin", default_value = "cilium")]
        cni: String,

        /// Service dataplane proxy mode (none, cni, orchestra)
        #[arg(long, visible_alias = "service-proxy", default_value = "none")]
        proxy_mode: String,

        /// Pod network CIDR (e.g. 10.244.0.0/16 or 10.10.0.0/16)
        #[arg(long, default_value = "10.244.0.0/16")]
        pod_cidr: String,

        /// Service ClusterIP CIDR
        #[arg(long, default_value = "10.96.0.0/12")]
        service_cidr: String,

        /// Wait for cluster to become Ready
        #[arg(long, default_value_t = false)]
        wait: bool,

        /// Timeout when waiting for cluster readiness (e.g. 10m)
        #[arg(long, default_value = "10m")]
        timeout: String,
    },

    /// List all clusters
    List,

    /// Get detailed information on a cluster
    Get {
        /// Cluster name or ID
        name: String,
    },

    /// Inspect cluster details, networking, and eBPF state
    Inspect {
        /// Cluster name or ID
        name: String,
    },

    /// Upgrade a cluster's Kubernetes version
    Upgrade {
        /// Cluster name or ID
        name: String,

        /// Target Kubernetes version
        #[arg(long, visible_alias = "kubernetes-version")]
        k8s_version: String,
    },

    /// Delete a cluster (or all clusters with --all)
    Delete {
        /// Cluster name or ID
        #[arg(required_unless_present = "all")]
        name: Option<String>,

        /// Delete all clusters and their node containers
        #[arg(long, default_value_t = false)]
        all: bool,

        /// Skip confirmation prompt
        #[arg(short, long, default_value_t = false)]
        yes: bool,
    },

    /// Start a stopped cluster
    Start {
        /// Cluster name or ID
        name: String,
    },

    /// Stop a running cluster
    Stop {
        /// Cluster name or ID
        name: String,
    },
}

#[derive(Args, Debug)]
pub struct NodeArgs {
    #[command(subcommand)]
    pub command: NodeCommands,
}

#[derive(Subcommand, Debug)]
pub enum NodeCommands {
    /// List nodes for a cluster
    List {
        /// Cluster name
        cluster: String,
    },

    /// Add a node to a cluster
    Add {
        /// Cluster name
        cluster: String,

        /// Role of node (worker or control-plane)
        #[arg(short, long, default_value = "worker")]
        role: String,
    },

    /// Remove a node from a cluster
    Remove {
        /// Cluster name
        cluster: String,

        /// Node name or ID
        node: String,
    },

    /// Get details for a specific node
    Get {
        /// Cluster name
        cluster: String,

        /// Node name or ID
        node: String,
    },

    /// Restart a node container
    Restart {
        /// Cluster name
        cluster: String,

        /// Node name or ID
        node: String,
    },

    /// Inspect a node's runtime and Kubernetes state
    Inspect {
        /// Cluster name
        cluster: String,

        /// Node name or ID
        node: String,
    },

    /// Execute a command inside a node container (e.g. `orchestra node exec -it <node> -- sh`)
    Exec {
        /// Keep stdin open
        #[arg(short = 'i', long = "interactive")]
        interactive: bool,

        /// Allocate a pseudo-TTY
        #[arg(short = 't', long = "tty")]
        tty: bool,

        /// Node name or container ID
        node: String,

        /// Command and arguments to execute inside the node container
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, num_args = 1..)]
        command: Vec<String>,
    },
}

#[derive(Args, Debug)]
pub struct NetworkArgs {
    #[command(subcommand)]
    pub command: NetworkCommands,
}

#[derive(Subcommand, Debug)]
pub enum NetworkCommands {
    /// Show network status for a cluster
    Status {
        /// Cluster name
        cluster: String,
    },

    /// Inspect detailed network topology and interfaces
    Inspect {
        /// Cluster name
        cluster: String,
    },

    /// Show active CNI and service proxy mode
    Mode {
        /// Cluster name
        cluster: String,
    },

    /// List service endpoints tracked by Orchestra
    Endpoints {
        /// Cluster name
        cluster: String,
    },

    /// Configure network/service-proxy settings
    Configure {
        /// Cluster name
        cluster: String,

        /// Service dataplane proxy mode (none, cni, orchestra)
        #[arg(long)]
        service_proxy: String,
    },
}

#[derive(Args, Debug)]
pub struct EbpfArgs {
    #[command(subcommand)]
    pub command: EbpfCommands,
}

#[derive(Subcommand, Debug)]
pub enum EbpfCommands {
    /// Enable the eBPF dataplane and attach Orchestra hooks
    Enable {
        /// Target bridge or network interface (defaults to orch-br0)
        #[arg(long, short)]
        interface: Option<String>,

        /// Print and activate the Orchestra eBPF Observability UI integration
        #[arg(long, short = 'u', alias = "with-ui")]
        ui: bool,
    },

    /// Show eBPF subsystem status
    Status,

    /// List Orchestra-owned eBPF programs
    Programs,

    /// List Orchestra-owned eBPF maps
    Maps,

    /// List attached eBPF links
    Links,

    /// Stream eBPF dataplane events
    Events,

    /// Inspect eBPF subsystem details
    Inspect,
}

#[derive(Args, Debug)]
pub struct KubernetesArgs {
    #[command(subcommand)]
    pub command: KubernetesCommands,
}

#[derive(Subcommand, Debug)]
pub enum KubernetesCommands {
    /// Show Kubernetes version matrix
    Version,

    /// Show Kubernetes control-plane status
    Status {
        /// Cluster name
        cluster: String,
    },

    /// Show Kubernetes nodes
    Nodes {
        /// Cluster name
        cluster: String,
    },

    /// Show Kubernetes system components
    Components {
        /// Cluster name
        cluster: String,
    },
}

#[derive(Args, Debug)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub command: ConfigCommands,
}

#[derive(Subcommand, Debug)]
pub enum ConfigCommands {
    /// View parsed configuration file
    View {
        /// Path to config file (YAML or TOML)
        #[arg(short, long)]
        file: PathBuf,
    },

    /// Validate a configuration file
    Validate {
        /// Path to config file (YAML or TOML)
        #[arg(short, long)]
        file: PathBuf,
    },

    /// Set a CLI/config key
    Set {
        /// Configuration key
        key: String,
        /// Configuration value
        value: String,
    },

    /// Show the current kubeconfig context
    CurrentContext,
}

#[derive(Args, Debug)]
pub struct DaemonArgs {
    #[command(subcommand)]
    pub command: DaemonCommands,
}

#[derive(Subcommand, Debug)]
pub enum DaemonCommands {
    /// Start the Orchestra daemon
    Start,

    /// Stop the Orchestra daemon
    Stop,

    /// Check Orchestra daemon status
    Status,

    /// Show Orchestra daemon logs
    Logs,
}

#[derive(Args, Debug)]
pub struct SystemArgs {
    #[command(subcommand)]
    pub command: SystemCommands,
}

#[derive(Subcommand, Debug)]
pub enum SystemCommands {
    /// Ping the daemon
    Ping,

    /// Retrieve daemon and system info
    Info,

    /// Check system & daemon health
    Health,

    /// Run system diagnostics
    Diagnostics,

    /// Print CLI version
    Version,
}

#[derive(Args, Debug)]
pub struct CompletionArgs {
    #[command(subcommand)]
    pub command: CompletionCommands,
}

#[derive(Subcommand, Debug)]
pub enum CompletionCommands {
    /// Generate bash completion script
    Bash,

    /// Generate zsh completion script
    Zsh,

    /// Generate fish completion script
    Fish,
}

#[derive(Args, Debug)]
pub struct MeshArgs {
    #[command(subcommand)]
    pub command: MeshCommands,
}

#[derive(Subcommand, Debug)]
pub enum MeshCommands {
    /// Enable Orchestra Mesh
    Enable,

    /// Disable Orchestra Mesh
    Disable,

    /// Initialize Orchestra Mesh control plane
    Init,

    /// Join a cluster to Orchestra Mesh
    Join {
        /// Cluster name to join
        cluster_name: String,
    },

    /// Leave (remove) a cluster from Orchestra Mesh
    #[command(name = "leave", alias = "deJoin", alias = "dejoin")]
    Leave {
        /// Cluster name to remove
        cluster_name: String,
    },

    /// Inspect Orchestra Mesh status
    Status,

    /// Inspect global mesh services
    Services(MeshServicesArgs),

    /// Inspect cross-cluster mesh routes
    Routes(MeshRoutesArgs),

    /// Inspect inter-cluster mesh connectivity
    Connectivity(MeshConnectivityArgs),
}

#[derive(Args, Debug)]
pub struct MeshServicesArgs {
    #[command(subcommand)]
    pub command: MeshServicesCommands,
}

#[derive(Subcommand, Debug)]
pub enum MeshServicesCommands {
    /// List global mesh services
    List,
}

#[derive(Args, Debug)]
pub struct MeshRoutesArgs {
    #[command(subcommand)]
    pub command: MeshRoutesCommands,
}

#[derive(Subcommand, Debug)]
pub enum MeshRoutesCommands {
    /// List cross-cluster mesh routes
    List,
}

#[derive(Args, Debug)]
pub struct MeshConnectivityArgs {
    #[command(subcommand)]
    pub command: MeshConnectivityCommands,
}

#[derive(Subcommand, Debug)]
pub enum MeshConnectivityCommands {
    /// Show inter-cluster connectivity status
    Status,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_parses_custom_pod_cidr_and_new_subcommands() {
        let cli = Cli::try_parse_from([
            "orchestra",
            "cluster",
            "create",
            "dev",
            "--kubernetes-version",
            "v1.37.1",
            "--pod-cidr",
            "10.10.0.0/16",
            "--network-plugin",
            "cilium",
            "--service-proxy",
            "cni",
        ])
        .unwrap();
        match cli.command {
            Commands::Cluster(ClusterArgs {
                command:
                    ClusterCommands::Create {
                        pod_cidr,
                        cni,
                        proxy_mode,
                        ..
                    },
            }) => {
                assert_eq!(pod_cidr, "10.10.0.0/16");
                assert_eq!(cni, "cilium");
                assert_eq!(proxy_mode, "cni");
            }
            _ => panic!("unexpected command"),
        }

        assert!(Cli::try_parse_from(["orchestra", "cluster", "inspect", "dev"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "node", "restart", "dev", "w1"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "orchestra",
                "network",
                "configure",
                "dev",
                "--service-proxy",
                "orchestra"
            ])
            .is_ok()
        );
        assert!(Cli::try_parse_from(["orchestra", "ebpf", "enable"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "ebpf", "enable", "--ui"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "ebpf", "enable", "-u"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "ebpf", "programs"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "kubernetes", "version"]).is_ok());
        assert!(
            Cli::try_parse_from(["orchestra", "config", "validate", "-f", "orchestra.yaml"])
                .is_ok()
        );
        assert!(Cli::try_parse_from(["orchestra", "daemon", "status"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "clusters", "delete", "--all", "--yes"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "enable"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "init"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "join", "cluster-a"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "leave", "cluster-a"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "deJoin", "cluster-a"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "dejoin", "cluster-a"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "disable"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "status"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "services", "list"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "routes", "list"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "mesh", "connectivity", "status"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "system", "health"]).is_ok());
        assert!(Cli::try_parse_from(["orchestra", "completion", "bash"]).is_ok());
        assert!(
            Cli::try_parse_from(["orchestra", "node", "exec", "-it", "my-node", "--", "sh"])
                .is_ok()
        );
        assert!(
            Cli::try_parse_from(["orchestra", "node", "exec", "-it", "my-node", "-", "sh"]).is_ok()
        );
        assert!(Cli::try_parse_from(["orchestra", "node", "exec", "-it", "my-node", "sh"]).is_ok());
    }
}
