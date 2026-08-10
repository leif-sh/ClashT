import { useTranslation } from "react-i18next";
import { ProfileForm } from "../../features/profiles/ProfileForm";
import { CompositeProfileDialog } from "../../features/profiles/CompositeProfileDialog";
import { ProfileList } from "../../features/profiles/ProfileList";
import { useProfiles } from "../../features/profiles/useProfiles";

export function ProfilesPage() {
  const { t } = useTranslation();
  const profiles = useProfiles();
  const busyImport = Object.values(profiles.progress).some(
    (progress) => progress.percent < 100,
  );

  return (
    <section className="page profiles-page">
      {profiles.errorCode && (
        <p className="callout error" role="alert">
          {t(`errors.${profiles.errorCode}`, {
            defaultValue: t("errors.unknown"),
          })}
          {profiles.errorDetail && (
            <span className="error-detail"> {profiles.errorDetail}</span>
          )}
        </p>
      )}

      <ProfileForm
        busy={busyImport}
        onCreate={profiles.create}
        onImport={profiles.importLocal}
      />

      <section className="panel composite-profile-panel">
        <CompositeProfileDialog
          profiles={profiles.profiles}
          busy={busyImport}
          onPreview={profiles.previewComposite}
          onCreate={profiles.createComposite}
          onUpdate={profiles.updateComposite}
          onGetHealth={profiles.getCompositeHealth}
        />
      </section>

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
          onRefreshComposite={profiles.refreshComposite}
          onSwitch={profiles.switchActive}
          onDelete={profiles.remove}
        />
      )}
    </section>
  );
}
