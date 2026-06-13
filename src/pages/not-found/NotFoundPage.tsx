import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";

export function NotFoundPage() {
  const { t } = useTranslation();

  return (
    <div className="page empty-page">
      <p className="eyebrow">404</p>
      <h1>{t("notFound.title")}</h1>
      <p>{t("notFound.description")}</p>
      <Link className="button-link" to="/dashboard">
        {t("notFound.back")}
      </Link>
    </div>
  );
}
