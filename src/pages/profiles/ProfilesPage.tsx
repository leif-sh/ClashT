import { useTranslation } from "react-i18next";
import { ProfileForm } from "../../features/profiles/ProfileForm";
import { ProfileList } from "../../features/profiles/ProfileList";
import { useProfiles } from "../../features/profiles/useProfiles";

export function ProfilesPage() {
  const { t } = useTranslation();
  const profiles = useProfiles();
  const importing = profiles.progress.import;
  const busyImport = importing !== undefined && importing.percent < 100;

  return (
    <section className="page profiles-page">
      <header className="page-header">
        <p className="eyebrow">{t("profiles.eyebrow")}</p>
        <h1>{t("profiles.title")}</h1>
        <p>{t("profiles.description")}</p>
      </header>

      {profiles.errorCode && (
        <p className="callout error" role="alert">
          {t(`errors.${profiles.errorCode}`, {
            defaultValue: t("errors.unknown"),
          })}
        </p>
      )}

      <ProfileForm
        busy={busyImport}
        onCreate={profiles.create}
        onImport={profiles.importLocal}
      />

      <div className="profiles-heading">
        <h2>{t("profiles.saved")}</h2>
        <button
          disabled={profiles.loading}
          onClick={() => void profiles.reload()}
        >
          {t("common.refresh")}
        </button>
      </div>

      {profiles.loading ? (
        <div className="panel" role="status">
          {t("common.working")}
        </div>
      ) : (
        <ProfileList
          profiles={profiles.profiles}
          progress={profiles.progress}
          onRename={profiles.rename}
          onUpdate={profiles.update}
          onRefresh={profiles.refresh}
          onSwitch={profiles.switchActive}
          onDelete={profiles.remove}
        />
      )}
    </section>
  );
}
