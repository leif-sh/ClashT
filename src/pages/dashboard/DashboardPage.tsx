import { useTranslation } from "react-i18next";
import { CoreStatusCard } from "../../features/core-status/CoreStatusCard";

export function DashboardPage() {
  const { t } = useTranslation();

  return (
    <div className="page">
      <header className="page-header">
        <p className="eyebrow">{t("dashboard.eyebrow")}</p>
        <h1>{t("dashboard.title")}</h1>
        <p>{t("dashboard.description")}</p>
      </header>

      <CoreStatusCard />
    </div>
  );
}
