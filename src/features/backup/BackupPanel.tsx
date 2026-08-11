import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { useTranslation } from "react-i18next";
import {
  deleteWebDav,
  downloadWebDav,
  exportBackup,
  getWebDavSettings,
  listWebDav,
  previewBackup,
  restoreBackup,
  saveWebDavSettings,
  testWebDav,
  uploadWebDav,
  type BackupRestorePreview,
  type WebDavSettings,
  type WebDavSnapshot,
} from "../../shared/api/backup";
import { normalizeCommandError } from "../../shared/api/errors";

const emptyWebDav: WebDavSettings = {
  schema_version: 1,
  service_url: "",
  username: "",
  remote_directory: "clasht",
  credential_target_id: "",
};

export function BackupPanel() {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [password, setPassword] = useState("");
  const [source, setSource] = useState("");
  const [preview, setPreview] = useState<BackupRestorePreview | null>(null);
  const [webdav, setWebdav] = useState(emptyWebDav);
  const [webdavPassword, setWebdavPassword] = useState("");
  const [snapshots, setSnapshots] = useState<WebDavSnapshot[]>([]);

  useEffect(() => {
    void getWebDavSettings().then((value) => value && setWebdav(value));
  }, []);

  async function run(action: () => Promise<unknown>) {
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }

  async function exportLocal() {
    const destination = await save({
      filters: [{ name: "clashT backup", extensions: ["cltbak"] }],
    });
    if (!destination || !password) return;
    await run(() => exportBackup(destination, password));
    setPassword("");
  }

  async function chooseRestore() {
    const selected = await open({
      multiple: false,
      filters: [{ name: "clashT backup", extensions: ["cltbak"] }],
    });
    if (typeof selected === "string") {
      setSource(selected);
      setPreview(null);
    }
  }

  async function downloadSnapshot(name: string) {
    const destination = await save({
      defaultPath: name,
      filters: [{ name: "clashT backup", extensions: ["cltbak"] }],
    });
    if (destination) await run(() => downloadWebDav(name, destination));
  }

  return (
    <section className="panel backup-panel">
      <div className="panel-heading">
        <div>
          <span className="eyebrow">{t("backup.eyebrow")}</span>
          <h2>{t("backup.title")}</h2>
        </div>
      </div>
      <p className="section-description">{t("backup.description")}</p>
      {error ? (
        <p className="callout error" role="alert">
          {t(`errors.${error}`)}
        </p>
      ) : null}
      <div className="backup-grid">
        <div className="backup-card">
          <h3>{t("backup.local")}</h3>
          <label>
            {t("backup.password")}
            <input
              type="password"
              value={password}
              disabled={busy}
              onChange={(e) => setPassword(e.target.value)}
            />
          </label>
          <div className="actions">
            <button
              disabled={busy || !password}
              onClick={() => void exportLocal()}
            >
              {t("backup.export")}
            </button>
            <button disabled={busy} onClick={() => void chooseRestore()}>
              {t("backup.choose")}
            </button>
          </div>
          {source ? (
            <p className="backup-file">{source.split(/[\\/]/).pop()}</p>
          ) : null}
          <div className="actions">
            <button
              disabled={busy || !source || !password}
              onClick={() =>
                void run(async () =>
                  setPreview(await previewBackup(source, password)),
                )
              }
            >
              {t("backup.preview")}
            </button>
          </div>
          {preview ? (
            <div className="backup-preview">
              <strong>{t("backup.previewTitle")}</strong>
              <p>
                {t("backup.previewSummary", {
                  profiles: preview.profile_count,
                  rules: preview.rule_count,
                  version: preview.app_version,
                })}
              </p>
              <button
                className="danger"
                disabled={busy}
                onClick={() => {
                  if (window.confirm(t("backup.restoreConfirm")))
                    void run(() =>
                      restoreBackup(source, password).then(() => {
                        setPassword("");
                        setPreview(null);
                        setSource("");
                      }),
                    );
                }}
              >
                {t("backup.restore")}
              </button>
            </div>
          ) : null}
        </div>
        <div className="backup-card">
          <h3>WebDAV</h3>
          <label>
            {t("backup.url")}
            <input
              value={webdav.service_url}
              onChange={(e) =>
                setWebdav({ ...webdav, service_url: e.target.value })
              }
            />
          </label>
          <label>
            {t("backup.username")}
            <input
              value={webdav.username}
              onChange={(e) =>
                setWebdav({ ...webdav, username: e.target.value })
              }
            />
          </label>
          <label>
            {t("backup.remoteDirectory")}
            <input
              value={webdav.remote_directory}
              onChange={(e) =>
                setWebdav({ ...webdav, remote_directory: e.target.value })
              }
            />
          </label>
          <label>
            {t("backup.webdavPassword")}
            <input
              type="password"
              value={webdavPassword}
              onChange={(e) => setWebdavPassword(e.target.value)}
            />
          </label>
          <div className="actions">
            <button
              disabled={busy}
              onClick={() =>
                void run(() =>
                  saveWebDavSettings(webdav, webdavPassword || undefined).then(
                    (saved) => {
                      setWebdav(saved);
                      setWebdavPassword("");
                    },
                  ),
                )
              }
            >
              {t("common.save")}
            </button>
            <button
              disabled={busy}
              onClick={() => void run(() => testWebDav())}
            >
              {t("backup.test")}
            </button>
            <button
              disabled={busy}
              onClick={() =>
                void run(async () => setSnapshots(await listWebDav()))
              }
            >
              {t("common.refresh")}
            </button>
            <button
              disabled={busy || !source}
              onClick={() =>
                void run(() =>
                  uploadWebDav(source).then(async () =>
                    setSnapshots(await listWebDav()),
                  ),
                )
              }
            >
              {t("backup.upload")}
            </button>
          </div>
          <div className="backup-snapshots">
            {snapshots.length ? (
              snapshots.slice(0, 10).map((snapshot) => (
                <div key={snapshot.name}>
                  <span>{snapshot.name}</span>
                  <div className="actions">
                    <button
                      onClick={() => void downloadSnapshot(snapshot.name)}
                    >
                      {t("backup.download")}
                    </button>
                    <button
                      className="danger"
                      onClick={() => {
                        if (window.confirm(t("backup.deleteConfirm")))
                          void run(() =>
                            deleteWebDav(snapshot.name).then(async () =>
                              setSnapshots(await listWebDav()),
                            ),
                          );
                      }}
                    >
                      {t("common.delete")}
                    </button>
                  </div>
                </div>
              ))
            ) : (
              <p>{t("backup.empty")}</p>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}
