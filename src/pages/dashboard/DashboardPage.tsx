import { CoreStatusCard } from "../../features/core-status/CoreStatusCard";
import { RuntimeSummary } from "../../features/dashboard/RuntimeSummary";

export function DashboardPage() {
  return (
    <div className="page dashboard-page">
      <RuntimeSummary />
      <CoreStatusCard />
    </div>
  );
}
