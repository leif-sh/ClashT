import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { getAppInfo } from "../../shared/api/app";
import { useUpdates } from "./UpdateProvider";
import type { UpdateMetadata, UpdateState } from "./updateMachine";

function metadataFrom(state: UpdateState): UpdateMetadata | undefined {
  return "metadata" in state ? state.metadata : undefined;
}

function formatBytes(value: number, locale: string): string {
  if (value < 1024) return `${value.toLocaleString(locale)} B`;
  const units = ["KiB", "MiB", "GiB"];
  let size = value;
  let unit = -1;
  do {
    size /= 1024;
    unit += 1;
  } while (size >= 1024 && unit < units.length - 1);
  return `${size.toLocaleString(locale, { maximumFractionDigits: 1 })} ${units[unit]}`;
}

function formatReleaseDate(value: string | undefined, locale: string) {
  if (!value) return undefined;
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return undefined;
  return new Intl.DateTimeFormat(locale, { dateStyle: "medium" }).format(date);
}

export function UpdatePanel() {
  const { i18n, t } = useTranslation();
  const { state, checkForUpdates, downloadUpdate, installUpdate } =
    useUpdates();
  const [currentVersion, setCurrentVersion] = useState<string>();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const installButtonRef = useRef<HTMLButtonElement>(null);
  const metadata = metadataFrom(state);
  const releaseDate = formatReleaseDate(metadata?.date, i18n.language);

  useEffect(() => {
    let active = true;
    void getAppInfo()
      .then((info) => {
        if (active) setCurrentVersion(info.version);
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, []);

  const isBusy = [
    "checking",
    "downloading",
    "preparing",
    "installing",
  ].includes(state.status);
  const errorCode = state.status === "error" ? state.publicCode : undefined;
  const retryTarget = state.status === "error" ? state.retryTarget : undefined;
  const statusKey = errorCode ? "error" : state.status;
  const progress = state.status === "downloading" ? state : undefined;
  const percent =
    progress?.total && progress.total > 0
      ? Math.min(100, Math.floor((progress.downloaded / progress.total) * 100))
      : undefined;

  const openInstallConfirmation = () => dialogRef.current?.showModal();
  const closeInstallConfirmation = () => {
    dialogRef.current?.close();
    installButtonRef.current?.focus();
  };

  return (
    <section className="panel update-panel" aria-labelledby="update-title">
      <div className="update-heading">
        <div>
          <span className="eyebrow">WINDOWS X64 / BETA</span>
          <h2 id="update-title">{t("updates.title")}</h2>
          <p>{t("updates.description")}</p>
        </div>
        <span
          className={`update-status update-status-${statusKey}`}
          role="status"
        >
          {t(`updates.status.${statusKey}`)}
        </span>
      </div>

      <div className="update-version-grid">
        <div>
          <span>{t("updates.currentVersion")}</span>
          <strong>
            {currentVersion ?? metadata?.currentVersion ?? t("common.unknown")}
          </strong>
        </div>
        <div>
          <span>{t("updates.channel")}</span>
          <strong>{t("updates.betaChannel")}</strong>
        </div>
      </div>

      <p className="callout warning update-warning">
        {t("updates.unsignedWarning")}
      </p>

      {errorCode ? (
        <p className="callout error" role="alert">
          {t(`updates.errors.${errorCode}`, {
            defaultValue: t("updates.errors.update_unknown"),
          })}
        </p>
      ) : null}

      {metadata ? (
        <div className="update-release">
          <div className="update-release-heading">
            <div>
              <span>{t("updates.availableVersion")}</span>
              <strong>{metadata.version}</strong>
            </div>
            {metadata.date && releaseDate ? (
              <time dateTime={metadata.date}>{releaseDate}</time>
            ) : null}
          </div>
          <p className="update-notes">
            {metadata.body || t("updates.noReleaseNotes")}
          </p>
          {metadata.bodyTruncated ? (
            <small>{t("updates.releaseNotesTruncated")}</small>
          ) : null}
        </div>
      ) : null}

      {progress ? (
        <div className="update-progress" aria-busy={percent === undefined}>
          <div>
            <span>{t("updates.downloading")}</span>
            <span>
              {progress.total
                ? t("updates.progressKnown", {
                    downloaded: formatBytes(progress.downloaded, i18n.language),
                    total: formatBytes(progress.total, i18n.language),
                    percent,
                  })
                : t("updates.progressUnknown", {
                    downloaded: formatBytes(progress.downloaded, i18n.language),
                  })}
            </span>
          </div>
          <progress
            max={100}
            value={percent}
            aria-label={t("updates.downloading")}
            aria-valuenow={percent}
          />
        </div>
      ) : null}

      <div className="update-actions">
        {state.status === "available" || retryTarget === "download" ? (
          <button
            className="primary"
            disabled={isBusy}
            onClick={() => void downloadUpdate()}
          >
            {t("updates.download")}
          </button>
        ) : state.status === "ready" || retryTarget === "install" ? (
          <button
            className="primary"
            disabled={isBusy}
            ref={installButtonRef}
            onClick={openInstallConfirmation}
          >
            {t("updates.installAndRestart")}
          </button>
        ) : (
          <button
            disabled={isBusy || state.status === "installing"}
            onClick={() => void checkForUpdates()}
          >
            {state.status === "checking"
              ? t("updates.checking")
              : t("updates.check")}
          </button>
        )}
        <p>
          {state.status === "available"
            ? t("updates.downloadDoesNotInstall")
            : state.status === "ready"
              ? t("updates.readyDescription")
              : t("updates.lastCheckDescription")}
        </p>
      </div>

      <dialog
        className="update-dialog"
        ref={dialogRef}
        onCancel={(event) => {
          event.preventDefault();
          closeInstallConfirmation();
        }}
      >
        <form method="dialog" onSubmit={(event) => event.preventDefault()}>
          <span className="eyebrow">{t("updates.confirmEyebrow")}</span>
          <h2>{t("updates.confirmTitle")}</h2>
          <p>{t("updates.confirmDescription")}</p>
          <ul>
            <li>{t("updates.confirmCore")}</li>
            <li>{t("updates.confirmProxy")}</li>
            <li>{t("updates.confirmRestart")}</li>
          </ul>
          <div className="update-dialog-actions">
            <button type="button" onClick={closeInstallConfirmation}>
              {t("common.cancel")}
            </button>
            <button
              className="primary"
              type="button"
              autoFocus
              onClick={() => {
                dialogRef.current?.close();
                void installUpdate();
              }}
            >
              {t("updates.confirmInstall")}
            </button>
          </div>
        </form>
      </dialog>
    </section>
  );
}
