import { useRef, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import type {
  Profile,
  ProfileProgress,
  SubscriptionDownloadStrategy,
} from "../../shared/api/profiles";

interface Props {
  profiles: Profile[];
  progress: Record<string, ProfileProgress>;
  onRename: (id: string, name: string) => Promise<unknown>;
  onUpdate: (
    id: string,
    url: string,
    interval: number,
    userAgent: string,
    strategy: SubscriptionDownloadStrategy,
  ) => Promise<unknown>;
  onRefresh: (id: string) => Promise<unknown>;
  onSwitch: (id: string) => Promise<unknown>;
  onDelete: (id: string) => Promise<unknown>;
}

function formatBytes(value: number | null, locale: string) {
  if (value === null) return "—";
  return new Intl.NumberFormat(locale, {
    style: "unit",
    unit: "megabyte",
    maximumFractionDigits: 1,
  }).format(value / 1024 / 1024);
}

function formatDate(value: string | null, locale: string) {
  return value ? new Intl.DateTimeFormat(locale).format(new Date(value)) : "—";
}

export function ProfileList({
  profiles,
  progress,
  onRename,
  onUpdate,
  onRefresh,
  onSwitch,
  onDelete,
}: Props) {
  const { t, i18n } = useTranslation();
  const [editing, setEditing] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<Profile | null>(null);
  const deleteDialog = useRef<HTMLDialogElement>(null);

  const openDeleteConfirmation = (profile: Profile) => {
    setPendingDelete(profile);
    deleteDialog.current?.showModal();
  };

  const closeDeleteConfirmation = () => deleteDialog.current?.close();

  const confirmDelete = () => {
    if (!pendingDelete) return;
    const id = pendingDelete.id;
    closeDeleteConfirmation();
    void onDelete(id);
  };

  if (profiles.length === 0) {
    return <div className="panel profile-empty">{t("profiles.empty")}</div>;
  }

  return (
    <>
      <div className="profile-list">
        {profiles.map((profile) => {
          const operation = progress[profile.id];
          const busy = operation !== undefined && operation.percent < 100;
          return (
            <article className="panel profile-card" key={profile.id}>
              <div className="panel-heading">
                <div>
                  <p className="eyebrow">
                    {t(`profiles.source.${profile.source_kind}`)}
                  </p>
                  <h2>{profile.name}</h2>
                </div>
                <span className={`status-pill status-${profile.status}`}>
                  {profile.is_active && <strong>{t("profiles.active")}</strong>}
                  {t(`profiles.status.${profile.status}`)}
                </span>
              </div>

              <dl className="profile-details">
                <div>
                  <dt>{t("profiles.sourceUrl")}</dt>
                  <dd>
                    {profile.masked_source_url ?? t("profiles.localManaged")}
                  </dd>
                </div>
                <div>
                  <dt>{t("profiles.updated")}</dt>
                  <dd>{formatDate(profile.last_success_at, i18n.language)}</dd>
                </div>
                <div>
                  <dt>{t("profiles.usage")}</dt>
                  <dd>
                    {formatBytes(
                      profile.subscription_usage.download,
                      i18n.language,
                    )}{" "}
                    /{" "}
                    {formatBytes(
                      profile.subscription_usage.total,
                      i18n.language,
                    )}
                  </dd>
                </div>
                <div>
                  <dt>{t("profiles.expires")}</dt>
                  <dd>
                    {formatDate(
                      profile.subscription_usage.expires_at,
                      i18n.language,
                    )}
                  </dd>
                </div>
                <div>
                  <dt>{t("profiles.nextUpdate")}</dt>
                  <dd>{formatDate(profile.next_update_at, i18n.language)}</dd>
                </div>
                {profile.subscription_user_agent && (
                  <div>
                    <dt>{t("profiles.userAgent")}</dt>
                    <dd>{profile.subscription_user_agent}</dd>
                  </div>
                )}
                {profile.subscription_download_strategy && (
                  <div>
                    <dt>{t("profiles.downloadStrategy")}</dt>
                    <dd>
                      {t(
                        `profiles.downloadStrategies.${profile.subscription_download_strategy}`,
                      )}
                    </dd>
                  </div>
                )}
              </dl>

              {operation && (
                <p className="callout" role="status">
                  {t(`profiles.progress.${operation.stage}`)} (
                  {operation.percent}
                  %)
                </p>
              )}
              {profile.last_error && (
                <p className="callout error" role="alert">
                  {t(`errors.${profile.last_error}`, {
                    defaultValue: t("errors.unknown"),
                  })}
                  {profile.update_paused_reason &&
                    ` ${t("profiles.updatePaused")}`}
                  {profile.last_error_detail && (
                    <span className="error-detail">
                      {" "}
                      {profile.last_error_detail}
                    </span>
                  )}
                </p>
              )}

              {editing === profile.id ? (
                <EditProfile
                  profile={profile}
                  busy={busy}
                  onCancel={() => setEditing(null)}
                  onRename={onRename}
                  onUpdate={onUpdate}
                />
              ) : (
                <div className="actions">
                  <button
                    disabled={busy}
                    onClick={() => setEditing(profile.id)}
                  >
                    {t("profiles.edit")}
                  </button>
                  {profile.source_kind === "subscription" && (
                    <button
                      disabled={busy}
                      onClick={() => void onRefresh(profile.id)}
                    >
                      {t("profiles.refresh")}
                    </button>
                  )}
                  <button
                    className="primary"
                    disabled={
                      busy || profile.is_active || profile.status !== "ready"
                    }
                    onClick={() => {
                      if (window.confirm(t("profiles.confirmSwitch"))) {
                        void onSwitch(profile.id);
                      }
                    }}
                  >
                    {t("profiles.switch")}
                  </button>
                  <button
                    className="danger-button"
                    disabled={busy || profile.is_active}
                    onClick={() => openDeleteConfirmation(profile)}
                  >
                    {t("profiles.delete")}
                  </button>
                </div>
              )}
            </article>
          );
        })}
      </div>
      <dialog
        aria-describedby="profile-delete-description"
        aria-labelledby="profile-delete-title"
        className="confirmation-dialog"
        ref={deleteDialog}
        onClose={() => setPendingDelete(null)}
      >
        <form method="dialog" onSubmit={(event) => event.preventDefault()}>
          <p className="eyebrow">{t("profiles.deleteConfirmEyebrow")}</p>
          <h2 id="profile-delete-title">{t("profiles.deleteConfirmTitle")}</h2>
          <p id="profile-delete-description">
            {t("profiles.deleteConfirmDescription", {
              name: pendingDelete?.name ?? "",
            })}
          </p>
          <div className="confirmation-dialog-actions">
            <button type="button" onClick={closeDeleteConfirmation}>
              {t("common.cancel")}
            </button>
            <button
              className="danger-button"
              type="button"
              onClick={confirmDelete}
            >
              {t("profiles.confirmDelete")}
            </button>
          </div>
        </form>
      </dialog>
    </>
  );
}

function EditProfile({
  profile,
  busy,
  onCancel,
  onRename,
  onUpdate,
}: {
  profile: Profile;
  busy: boolean;
  onCancel: () => void;
  onRename: Props["onRename"];
  onUpdate: Props["onUpdate"];
}) {
  const { t } = useTranslation();
  const [name, setName] = useState(profile.name);
  const [url, setUrl] = useState("");
  const [interval, setInterval] = useState(
    profile.update_interval_minutes ?? 1440,
  );
  const [strategy, setStrategy] = useState<SubscriptionDownloadStrategy>(
    profile.subscription_download_strategy ?? "prefer_proxy",
  );

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (name !== profile.name) await onRename(profile.id, name);
    if (profile.source_kind === "subscription") {
      const changed =
        url.length > 0 ||
        interval !== (profile.update_interval_minutes ?? 1440) ||
        strategy !== (profile.subscription_download_strategy ?? "prefer_proxy");
      if (!changed) {
        onCancel();
        return;
      }
      if (url && !window.confirm(t("profiles.confirmSourceChange"))) return;
      if (
        await onUpdate(
          profile.id,
          url,
          interval,
          profile.subscription_user_agent ?? "mihomo",
          strategy,
        )
      ) {
        onCancel();
      }
      return;
    }
    onCancel();
  }

  return (
    <form className="profile-edit" onSubmit={submit}>
      <label>
        {t("profiles.name")}
        <input
          value={name}
          maxLength={80}
          required
          onChange={(event) => setName(event.target.value)}
        />
      </label>
      {profile.source_kind === "subscription" && (
        <>
          <label>
            {t("profiles.newUrl")}
            <input
              value={url}
              type="url"
              maxLength={2048}
              placeholder={t("profiles.keepUrl")}
              onChange={(event) => setUrl(event.target.value)}
            />
          </label>
          <label>
            {t("profiles.interval")}
            <input
              value={interval}
              type="number"
              min={15}
              max={10080}
              onChange={(event) => setInterval(Number(event.target.value))}
            />
          </label>
          <label>
            {t("profiles.downloadStrategy")}
            <select
              aria-label={t("profiles.downloadStrategy")}
              value={strategy}
              onChange={(event) =>
                setStrategy(event.target.value as SubscriptionDownloadStrategy)
              }
            >
              <option value="prefer_proxy">
                {t("profiles.downloadStrategies.prefer_proxy")}
              </option>
              <option value="prefer_direct">
                {t("profiles.downloadStrategies.prefer_direct")}
              </option>
              <option value="only_proxy">
                {t("profiles.downloadStrategies.only_proxy")}
              </option>
              <option value="only_direct">
                {t("profiles.downloadStrategies.only_direct")}
              </option>
            </select>
            <small>{t("profiles.downloadStrategyHelp")}</small>
          </label>
        </>
      )}
      <div className="actions">
        <button className="primary" disabled={busy} type="submit">
          {t("profiles.save")}
        </button>
        <button disabled={busy} type="button" onClick={onCancel}>
          {t("profiles.cancel")}
        </button>
      </div>
    </form>
  );
}
