//! Orchestra Mesh isolated eBPF hook descriptors.
//!
//! All programs and maps in this module are pinned strictly under
//! `/sys/fs/bpf/orchestra/mesh/{programs,maps,links,pins}` and attach only
//! to Orchestra-owned `orch-*` interfaces so Cilium and Calico dataplanes
//! remain completely unmodified.

/// Canonical pin root for Orchestra Mesh eBPF objects.
pub const ORCHESTRA_MESH_BPF_ROOT: &str = "/sys/fs/bpf/orchestra/mesh";

/// TC hook priority chosen to coexist after CNI-owned programs without displacing them.
pub const ORCHESTRA_MESH_TC_PRIORITY: u16 = 50;

/// Program names exported by Orchestra Mesh eBPF dataplane.
pub const PROG_MESH_TC_INGRESS: &str = "orchestra_mesh_tc_ingress";
pub const PROG_MESH_TC_EGRESS: &str = "orchestra_mesh_tc_egress";

/// Map names pinned under `/sys/fs/bpf/orchestra/mesh/maps/`.
pub const MAP_MESH_TUNNELS: &str = "orchestra_mesh_tunnels";
pub const MAP_MESH_TELEMETRY: &str = "orchestra_mesh_telemetry";
