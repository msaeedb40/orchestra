import { Routes } from '@angular/router';
import { MainLayoutComponent } from './layouts/main-layout/main-layout.component';

export const routes: Routes = [
  {
    path: '',
    component: MainLayoutComponent,
    children: [
      { path: '', pathMatch: 'full', redirectTo: 'dashboard' },
      {
        path: 'dashboard',
        loadComponent: () =>
          import('./features/dashboard/dashboard.component').then((m) => m.DashboardComponent),
      },
      {
        path: 'clusters',
        loadComponent: () =>
          import('./features/clusters/clusters.component').then((m) => m.ClustersComponent),
      },
      {
        path: 'nodes',
        loadComponent: () =>
          import('./features/nodes/nodes.component').then((m) => m.NodesComponent),
      },
      {
        path: 'ebpf',
        loadComponent: () =>
          import('./features/ebpf/ebpf-explorer.component').then((m) => m.EbpfExplorerComponent),
      },
      {
        path: 'dataplane',
        loadComponent: () =>
          import('./features/dataplane/dataplane.component').then((m) => m.DataplaneComponent),
      },
      {
        path: 'topology',
        loadComponent: () =>
          import('./features/topology/topology.component').then((m) => m.TopologyComponent),
      },
      {
        path: 'requests',
        loadComponent: () =>
          import('./features/request-management/requests-overview.component').then(
            (m) => m.RequestsOverviewComponent,
          ),
      },
      {
        path: 'settings',
        loadComponent: () =>
          import('./features/settings/settings.component').then((m) => m.SettingsComponent),
      },
      {
        path: 'kubernetes',
        loadComponent: () =>
          import('./features/common/telemetry-view.component').then((m) => m.TelemetryViewComponent),
        data: { section: 'Infrastructure', title: 'Kubernetes', description: 'Namespaces, pods, services, and deployments discovered via Orchestra Core.' },
      },
      {
        path: 'flows',
        loadComponent: () =>
          import('./features/common/telemetry-view.component').then((m) => m.TelemetryViewComponent),
        data: { section: 'Network', title: 'Network Flows', description: 'Streaming L3/L4/L7 flow events with verdict filters kept outside Prometheus.' },
      },
      {
        path: 'observability',
        loadComponent: () =>
          import('./features/common/telemetry-view.component').then((m) => m.TelemetryViewComponent),
        data: { section: 'Observability', title: 'Metrics & Tracing', description: 'PromQL metrics, Grafana deep-links, distributed tracing, and profiling.' },
      },
      {
        path: 'events',
        loadComponent: () =>
          import('./features/common/telemetry-view.component').then((m) => m.TelemetryViewComponent),
        data: { section: 'Observability', title: 'Events', description: 'Real-time bounded kernel and platform event stream.' },
      },
      {
        path: 'diagnostics',
        loadComponent: () =>
          import('./features/common/telemetry-view.component').then((m) => m.TelemetryViewComponent),
        data: { section: 'Observability', title: 'Diagnostics', description: 'Kernel diagnostics, node diagnostics, and subsystem health checks.' },
      },
      {
        path: 'security',
        loadComponent: () =>
          import('./features/common/telemetry-view.component').then((m) => m.TelemetryViewComponent),
        data: { section: 'Security', title: 'Security Policies', description: 'Network policies, suspicious traffic, violations, and RBAC-gated actions.' },
      },
      {
        path: 'alerts',
        loadComponent: () =>
          import('./features/common/telemetry-view.component').then((m) => m.TelemetryViewComponent),
        data: { section: 'Security', title: 'Alerts', description: 'Operational and security alerts synced with Alertmanager.' },
      },
    ],
  },
  { path: '**', redirectTo: 'dashboard' },
];
