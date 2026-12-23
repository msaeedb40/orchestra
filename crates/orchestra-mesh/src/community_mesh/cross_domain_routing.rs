//! VRF/table-isolated cross-domain route exchange.

use ipnet::Ipv4Net;
use serde::{Deserialize, Serialize};

/// Authorized cross-domain route entry isolated in a dedicated VRF/table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossDomainRoute {
    pub source_domain: String,
    pub target_domain: String,
    pub prefix: Ipv4Net,
    pub gateway_name: String,
    pub vrf_table: u32,
}

/// Tracks cross-domain routes exchanged through federation gateways.
#[derive(Debug, Clone, Default)]
pub struct CrossDomainRouter {
    routes: Vec<CrossDomainRoute>,
}

impl CrossDomainRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn install_route(&mut self, route: CrossDomainRoute) {
        if !self.routes.contains(&route) {
            self.routes.push(route);
        }
    }

    pub fn remove_domain_routes(&mut self, domain: &str) {
        self.routes
            .retain(|r| r.source_domain != domain && r.target_domain != domain);
    }

    pub fn clear(&mut self) {
        self.routes.clear();
    }

    pub fn list(&self) -> &[CrossDomainRoute] {
        &self.routes
    }
}
