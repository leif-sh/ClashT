import { useCoreStatus } from "../../features/core-status/useCoreStatus";
import { EnvironmentSummary } from "../../features/dashboard/EnvironmentSummary";
import { RuntimeSummary } from "../../features/dashboard/RuntimeSummary";
import { ApplicationResourceSummary } from "../../features/dashboard/ApplicationResourceSummary";
import { TrafficSummary } from "../../features/monitoring/TrafficSummary";
import { useMonitoring } from "../../features/monitoring/useMonitoring";

export function DashboardPage() {
  const monitoring = useMonitoring(["traffic", "connections"]);
  const core = useCoreStatus();
  return (
    <div className="page dashboard-page">
      <div className="dashboard-metric-grid">
        <TrafficSummary
          samples={monitoring.traffic}
          connectionCount={monitoring.connections?.total_count ?? 0}
          phase={monitoring.status.traffic}
        />
        <RuntimeSummary />
        <ApplicationResourceSummary />
        <EnvironmentSummary coreStatus={core.status} />
      </div>
    </div>
  );
}
