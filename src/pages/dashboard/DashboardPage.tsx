import { CoreStatusCard } from "../../features/core-status/CoreStatusCard";
import { RuntimeSummary } from "../../features/dashboard/RuntimeSummary";
import { ApplicationResourceSummary } from "../../features/dashboard/ApplicationResourceSummary";
import { TrafficSummary } from "../../features/monitoring/TrafficSummary";
import { useMonitoring } from "../../features/monitoring/useMonitoring";

export function DashboardPage() {
  const monitoring = useMonitoring(["traffic", "connections"]);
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
      </div>
      <CoreStatusCard />
    </div>
  );
}
