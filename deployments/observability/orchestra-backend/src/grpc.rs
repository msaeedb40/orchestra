use chrono::Utc;
use std::pin::Pin;
use tokio::sync::mpsc;
use tonic::{Request, Response, Status};

pub mod orchestra {
    pub mod common {
        #[allow(dead_code)]
        pub mod v1 {
            tonic::include_proto!("orchestra.common.v1");
        }
    }
    pub mod dataplane {
        pub mod v1 {
            tonic::include_proto!("orchestra.dataplane.v1");
        }
    }
    pub mod diagnostics {
        pub mod v1 {
            tonic::include_proto!("orchestra.diagnostics.v1");
        }
    }
    pub mod events {
        pub mod v1 {
            tonic::include_proto!("orchestra.events.v1");
        }
    }
}

pub mod observability {
    pub mod v1 {
        tonic::include_proto!("observability.v1");
    }
}

use crate::integration::CoreAdapter;
use observability::v1 as obs_v1;
use observability::v1::flow_service_server::FlowService;
use observability::v1::metrics_service_server::MetricsService;
use observability::v1::telemetry_service_server::TelemetryService;
use orchestra::common::v1::Timestamp;
use orchestra::dataplane::v1 as dp_v1;
use orchestra::dataplane::v1::dataplane_service_server::DataplaneService;
use orchestra::diagnostics::v1 as diag_v1;
use orchestra::diagnostics::v1::diagnostics_service_server::DiagnosticsService;
use orchestra::events::v1 as ev_v1;
use orchestra::events::v1::event_service_server::EventService;

fn now_ts() -> Timestamp {
    let now = Utc::now();
    Timestamp {
        seconds: now.timestamp(),
        nanos: now.timestamp_subsec_nanos() as i32,
    }
}

#[derive(Clone)]
pub struct BackendGrpcServices {
    pub adapter: CoreAdapter,
}

#[tonic::async_trait]
impl DataplaneService for BackendGrpcServices {
    async fn get_dataplane_status(
        &self,
        request: Request<dp_v1::GetDataplaneStatusRequest>,
    ) -> Result<Response<dp_v1::GetDataplaneStatusResponse>, Status> {
        let cluster_id = request.into_inner().cluster_id;
        let info = self.adapter.discover_dataplane(&cluster_id);
        Ok(Response::new(dp_v1::GetDataplaneStatusResponse {
            cluster_id: info.cluster_id,
            provider: Some(dp_v1::DataplaneProviderInfo {
                primary_cni: info.primary_cni,
                dataplane_mode: info.dataplane_mode,
                kube_proxy_replacement: info.kube_proxy_replacement,
                version: "unknown".to_string(),
                health: info.health,
                discovered_by: info.discovered_by,
            }),
            observed_at: Some(now_ts()),
        }))
    }

    async fn get_dataplane_stats(
        &self,
        request: Request<dp_v1::GetDataplaneStatsRequest>,
    ) -> Result<Response<dp_v1::GetDataplaneStatsResponse>, Status> {
        let req = request.into_inner();
        Ok(Response::new(dp_v1::GetDataplaneStatsResponse {
            cluster_id: req.cluster_id,
            node_id: req.node_id,
            stats: Some(dp_v1::DataplaneStats::default()),
            observed_at: Some(now_ts()),
        }))
    }
}

#[tonic::async_trait]
impl DiagnosticsService for BackendGrpcServices {
    async fn get_diagnostics_summary(
        &self,
        request: Request<diag_v1::GetDiagnosticsSummaryRequest>,
    ) -> Result<Response<diag_v1::GetDiagnosticsSummaryResponse>, Status> {
        let req = request.into_inner();
        Ok(Response::new(diag_v1::GetDiagnosticsSummaryResponse {
            cluster_id: req.cluster_id,
            overall_status: "degraded".to_string(),
            components: vec![diag_v1::ComponentHealth {
                component: "orchestra-core-adapter".to_string(),
                status: "degraded".to_string(),
                message: "Awaiting connection to Orchestra Core gRPC endpoint".to_string(),
                checked_at: Some(now_ts()),
            }],
        }))
    }

    async fn list_diagnostic_issues(
        &self,
        _request: Request<diag_v1::ListDiagnosticIssuesRequest>,
    ) -> Result<Response<diag_v1::ListDiagnosticIssuesResponse>, Status> {
        Ok(Response::new(diag_v1::ListDiagnosticIssuesResponse {
            issues: Vec::new(),
        }))
    }
}

type EventStream =
    Pin<Box<dyn futures::Stream<Item = Result<ev_v1::PlatformEvent, Status>> + Send>>;

#[tonic::async_trait]
impl EventService for BackendGrpcServices {
    async fn list_events(
        &self,
        _request: Request<ev_v1::ListEventsRequest>,
    ) -> Result<Response<ev_v1::ListEventsResponse>, Status> {
        Ok(Response::new(ev_v1::ListEventsResponse {
            events: Vec::new(),
        }))
    }

    type StreamEventsStream = EventStream;

    async fn stream_events(
        &self,
        _request: Request<ev_v1::StreamEventsRequest>,
    ) -> Result<Response<Self::StreamEventsStream>, Status> {
        let (_tx, rx) = mpsc::channel(64);
        let stream = Box::pin(futures::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        }));
        Ok(Response::new(stream))
    }
}

#[tonic::async_trait]
impl MetricsService for BackendGrpcServices {
    async fn query_metric(
        &self,
        _request: Request<obs_v1::QueryMetricRequest>,
    ) -> Result<Response<obs_v1::QueryMetricResponse>, Status> {
        Ok(Response::new(obs_v1::QueryMetricResponse {
            source: "prometheus".to_string(),
            degraded: true,
            message: "Prometheus HTTP integration pending live endpoint configuration".to_string(),
            samples: Vec::new(),
        }))
    }

    async fn query_metric_range(
        &self,
        _request: Request<obs_v1::QueryMetricRangeRequest>,
    ) -> Result<Response<obs_v1::QueryMetricRangeResponse>, Status> {
        Ok(Response::new(obs_v1::QueryMetricRangeResponse {
            source: "prometheus".to_string(),
            degraded: true,
            message: "Prometheus HTTP integration pending live endpoint configuration".to_string(),
            series: Vec::new(),
        }))
    }
}

type FlowStream =
    Pin<Box<dyn futures::Stream<Item = Result<obs_v1::NetworkFlow, Status>> + Send>>;

#[tonic::async_trait]
impl FlowService for BackendGrpcServices {
    async fn list_flows(
        &self,
        _request: Request<obs_v1::ListFlowsRequest>,
    ) -> Result<Response<obs_v1::ListFlowsResponse>, Status> {
        Ok(Response::new(obs_v1::ListFlowsResponse {
            flows: Vec::new(),
        }))
    }

    type StreamFlowsStream = FlowStream;

    async fn stream_flows(
        &self,
        _request: Request<obs_v1::StreamFlowsRequest>,
    ) -> Result<Response<Self::StreamFlowsStream>, Status> {
        let (_tx, rx) = mpsc::channel(128);
        let stream = Box::pin(futures::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        }));
        Ok(Response::new(stream))
    }
}

type TelemetryStream =
    Pin<Box<dyn futures::Stream<Item = Result<obs_v1::TelemetryBatch, Status>> + Send>>;

#[tonic::async_trait]
impl TelemetryService for BackendGrpcServices {
    async fn get_telemetry_health(
        &self,
        _request: Request<obs_v1::GetTelemetryHealthRequest>,
    ) -> Result<Response<obs_v1::GetTelemetryHealthResponse>, Status> {
        Ok(Response::new(obs_v1::GetTelemetryHealthResponse {
            overall_status: "degraded".to_string(),
            subsystems: vec![
                obs_v1::SubsystemStatus {
                    name: "orchestra-core-adapter".to_string(),
                    available: false,
                    status: "awaiting_connection".to_string(),
                    message: "Will retry with exponential backoff".to_string(),
                },
                obs_v1::SubsystemStatus {
                    name: "prometheus".to_string(),
                    available: false,
                    status: "unverified".to_string(),
                    message: "UI continues operating without historical metrics".to_string(),
                },
                obs_v1::SubsystemStatus {
                    name: "grafana".to_string(),
                    available: false,
                    status: "unverified".to_string(),
                    message: "Native Angular UI continues operating".to_string(),
                },
            ],
            checked_at: Some(now_ts()),
        }))
    }

    type StreamTelemetryStream = TelemetryStream;

    async fn stream_telemetry(
        &self,
        _request: Request<obs_v1::StreamTelemetryRequest>,
    ) -> Result<Response<Self::StreamTelemetryStream>, Status> {
        let (_tx, rx) = mpsc::channel(64);
        let stream = Box::pin(futures::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item, rx))
        }));
        Ok(Response::new(stream))
    }
}
