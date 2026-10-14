import { useRef, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import type { Profile, ProfileProgress } from "../../shared/api/profiles";

interface Props {
  profiles: Profile[];
  progress: Record<string, ProfileProgress>;
  onRename: (id: string, name: string) => Promise<unknown>;
  onUpdate: (
    id: string,
    url: string,
    interval: number,
    userAgent: string,
  ) => Promise<unknown>;
  onRefresh: (id: string) => Promise<unknown>;
  onRefreshComposite: (id: string) => Promise<unknown>;
  onSwitch: (id: string) => Promise<unknown>;
  onDelete: (id: string) => Promise<unknown>;
}

function formatBytes(value: number | null, locale: string) {
  if (value === null) return "—";
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return `${new Intl.NumberFormat(locale, { maximumFractionDigits: 2 }).format(value)} ${units[index]}`;
}

function formatDate(value: string | null, locale: string) {
  return value ? new Intl.DateTimeFormat(locale).format(new Date(value)) : "—";
}

function formatExpiry(value: string | null, locale: string) {
  const date = value ? new Date(value) : null;
  if (!date || !Number.isFinite(date.getTime()) || date.getTime() <= 0)
    return "—";
  return new Intl.DateTimeFormat(locale, {
    dateStyle: "medium",
    timeStyle: "medium",
  }).format(date);
}

export function ProfileList({
  profiles,
  progress,
  onRename,
  onUpdate,
  onRefresh,
  onRefreshComposite,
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
          const usage = profile.subscription_usage;
          const remaining =
            usage.total !== null &&
            usage.upload !== null &&
            usage.download !== null
              ? Math.max(0, usage.total - usage.upload - usage.download)
              : null;
          const remainingLabel = usage.remaining_label;
          const expiresLabel = usage.expires_label;
          const expiry = formatExpiry(usage.expires_at, i18n.language);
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
                    {remaining !== null
                      ? formatBytes(remaining, i18n.language)
                      : remainingLabel &&
                          /^(不限量|无限流量|unlimited)$/i.test(remainingLabel)
                        ? t("profiles.unlimitedTraffic")
                        : (remainingLabel ?? "—")}
                  </dd>
                </div>
                {(expiry !== "—" || expiresLabel) && (
                  <div>
                    <dt>{t("profiles.expires")}</dt>
                    <dd>
                      {expiry !== "—"
                        ? expiry
                        : expiresLabel &&
                            /^(不限时|长期有效|永久有效|永不过期|unlimited|never)$/i.test(
                              expiresLabel,
                            )
                          ? t("profiles.unlimitedTime")
                          : expiresLabel}
                    </dd>
                  </div>
                )}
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
                {profile.source_kind === "composite" && (
                  <div>
                    <dt>{t("profiles.composite.members")}</dt>
                    <dd>{profile.composite_member_count}</dd>
                  </div>
                )}
                {profile.referenced_by_count > 0 && (
                  <div>
                    <dt>{t("profiles.composite.references")}</dt>
                    <dd>
                      {t("profiles.composite.referenceCount", {
                        count: profile.referenced_by_count,
                      })}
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
                  {profile.source_kind === "composite" && (
                    <button
                      disabled={busy}
                      onClick={() => void onRefreshComposite(profile.id)}
                    >
                      {t("profiles.composite.refresh")}
                    </button>
                  )}
                  <button
                    className="primary"
                    disabled={
                      busy ||
                      profile.is_active ||
                      (profile.status !== "ready" &&
                        !(
                          profile.source_kind === "composite" &&
                          profile.status === "degraded"
                        ))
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
                    disabled={
                      busy ||
                      profile.is_active ||
                      profile.referenced_by_count > 0
                    }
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

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (name !== profile.name) await onRename(profile.id, name);
    if (profile.source_kind === "subscription") {
      const changed =
        url.length > 0 ||
        interval !== (profile.update_interval_minutes ?? 1440);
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
