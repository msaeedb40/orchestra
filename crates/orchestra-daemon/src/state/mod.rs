//! Shared daemon application state and dependencies.

use orchestra_ebpf::ServiceDataplane;
use orchestra_mesh::MeshControlPlane;
use orchestra_observability::{EventCollector, MetricsRegistry};
use orchestra_runtime::OrchestraRuntime;
use orchestra_security::{
    AuditLogger, IsolationChecker, RbacEnforcer, SecurityPolicy, TokenManager,
};
use orchestra_storage::database::Database;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Central shared state passed to gRPC service handlers.
#[derive(Clone)]
pub struct DaemonState {
    pub db: Database,
    pub runtime: OrchestraRuntime,
    pub dataplane: ServiceDataplane,
    pub mesh: Arc<RwLock<MeshControlPlane>>,
    pub metrics: MetricsRegistry,
    pub events: EventCollector,
    pub security_policy: SecurityPolicy,
    pub rbac: RbacEnforcer,
    pub tokens: TokenManager,
    pub audit: AuditLogger,
    pub isolation: IsolationChecker,
}

impl DaemonState {
    /// Constructs daemon state with default security policies and audit logging.
    pub fn new(db: Database, runtime: impl Into<OrchestraRuntime>) -> Self {
        Self {
            db,
            runtime: runtime.into(),
            dataplane: ServiceDataplane::new(),
            mesh: Arc::new(RwLock::new(MeshControlPlane::new())),
            metrics: MetricsRegistry::new(),
            events: EventCollector::new(1024),
            security_policy: SecurityPolicy::default(),
            rbac: RbacEnforcer::default(),
            tokens: TokenManager::new(),
            audit: AuditLogger::default(),
            isolation: IsolationChecker::new(),
        }
    }

    /// Constructs daemon state with explicit security configuration.
    pub fn with_security(
        db: Database,
        runtime: impl Into<OrchestraRuntime>,
        security_policy: SecurityPolicy,
        rbac: RbacEnforcer,
        tokens: TokenManager,
        audit: AuditLogger,
        isolation: IsolationChecker,
    ) -> Self {
        Self {
            db,
            runtime: runtime.into(),
            dataplane: ServiceDataplane::new(),
            mesh: Arc::new(RwLock::new(MeshControlPlane::new())),
            metrics: MetricsRegistry::new(),
            events: EventCollector::new(1024),
            security_policy,
            rbac,
            tokens,
            audit,
            isolation,
        }
    }

    /// Creates an in-memory test state using the default containerd runtime provider.
    pub async fn in_memory() -> Result<Self, Box<dyn std::error::Error>> {
        let db = Database::open_in_memory()?;
        orchestra_storage::run_migrations(&db).await?;
        let runtime = OrchestraRuntime::default_containerd();
        Ok(Self::new(db, runtime))
    }
}
