import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useTranslation } from "react-i18next";
import {
  chooseImportFile,
  commitImport,
  discardImportPreview,
  getUrlSchemeStatus,
  getImportPreview,
  onImportPreviewFailed,
  onImportPreviewReady,
  previewImportFile,
  previewImportText,
  setClashSchemeOwnership,
  type ImportPreview,
  type ImportSourceKind,
  type UrlSchemeStatus,
} from "../../shared/api/profiles";
import { normalizeCommandError } from "../../shared/api/errors";

interface Props {
  busy: boolean;
  onImported: () => Promise<unknown>;
}

type Tab = "url" | "text" | "clipboard" | "file";

export function ImportDialog({ busy, onImported }: Props) {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const [tab, setTab] = useState<Tab>("url");
  const [input, setInput] = useState("");
  const [preview, setPreview] = useState<ImportPreview | null>(null);
  const [name, setName] = useState("");
  const [allowDuplicate, setAllowDuplicate] = useState(false);
  const [working, setWorking] = useState(false);
  const [errorCode, setErrorCode] = useState<string | null>(null);
  const [schemeStatus, setSchemeStatus] = useState<UrlSchemeStatus | null>(
    null,
  );

  const showPreview = (value: ImportPreview) => {
    setPreview(value);
    setName(value.suggested_name);
    setInput("");
    setAllowDuplicate(false);
    setErrorCode(null);
    if (!dialog.current?.open) dialog.current?.showModal();
  };

  const fail = (error: unknown) => {
    setErrorCode(normalizeCommandError(error).code);
  };

  const inspectText = async (text: string, sourceKind: ImportSourceKind) => {
    if (!text.trim()) return;
    setWorking(true);
    try {
      showPreview(await previewImportText({ text, source_kind: sourceKind }));
    } catch (error) {
      fail(error);
    } finally {
      setInput("");
      setWorking(false);
    }
  };

  const inspectFile = async (path?: string) => {
    const selected = path ?? (await chooseImportFile());
    if (!selected) return;
    setWorking(true);
    try {
      showPreview(await previewImportFile(selected));
    } catch (error) {
      fail(error);
    } finally {
      setWorking(false);
    }
  };
  const inspectFileRef = useRef(inspectFile);
  useEffect(() => {
    inspectFileRef.current = inspectFile;
  });

  useEffect(() => {
    let disposed = false;
    const pendingPreviewId = sessionStorage.getItem("clasht.importPreviewId");
    if (pendingPreviewId) {
      sessionStorage.removeItem("clasht.importPreviewId");
      void getImportPreview(pendingPreviewId)
        .then((value) => {
          if (!disposed) showPreview(value);
        })
        .catch(fail);
    }
    const subscriptions = [
      onImportPreviewReady((previewId) => {
        void getImportPreview(previewId)
          .then((value) => {
            if (!disposed) showPreview(value);
          })
          .catch(fail);
      }),
      onImportPreviewFailed((failure) => {
        if (!disposed) setErrorCode(failure.code);
      }),
      getCurrentWindow().onDragDropEvent((event) => {
        if (
          !disposed &&
          dialog.current?.open &&
          event.payload.type === "drop" &&
          event.payload.paths.length > 0
        ) {
          void inspectFileRef.current(event.payload.paths[0]);
        }
      }),
    ];
    return () => {
      disposed = true;
      void Promise.all(subscriptions).then((unlisteners) =>
        unlisteners.forEach((unlisten) => unlisten()),
      );
    };
  }, []);

  const close = () => {
    if (preview) void discardImportPreview(preview.preview_id);
    setInput("");
    setPreview(null);
    setErrorCode(null);
    dialog.current?.close();
  };

  const open = () => {
    dialog.current?.showModal();
    void getUrlSchemeStatus().then(setSchemeStatus).catch(fail);
  };

  const toggleClashScheme = async () => {
    if (!schemeStatus) return;
    const enabled = schemeStatus.clash_owner !== "clasht";
    const confirmed =
      schemeStatus.clash_owner !== "other" ||
      window.confirm(t("profiles.import.schemeConflictConfirm"));
    if (!confirmed) return;
    setWorking(true);
    try {
      setSchemeStatus(await setClashSchemeOwnership(enabled, confirmed));
    } catch (error) {
      fail(error);
    } finally {
      setWorking(false);
    }
  };

  const submit = async () => {
    if (!preview) return;
    setWorking(true);
    try {
      await commitImport({
        preview_id: preview.preview_id,
        name,
        confirmed: true,
        allow_duplicate: allowDuplicate,
      });
      setPreview(null);
      dialog.current?.close();
      await onImported();
    } catch (error) {
      fail(error);
    } finally {
      setWorking(false);
    }
  };

  const readClipboard = async () => {
    try {
      await inspectText(await navigator.clipboard.readText(), "clipboard");
    } catch (error) {
      fail(error);
    }
  };

  return (
    <section className="panel import-profile-panel">
      <div>
        <p className="eyebrow">{t("profiles.import.eyebrow")}</p>
        <h2>{t("profiles.import.title")}</h2>
        <p>{t("profiles.import.description")}</p>
      </div>
      <button className="primary" disabled={busy} onClick={open}>
        {t("profiles.import.open")}
      </button>

      <dialog
        className="import-dialog"
        ref={dialog}
        onCancel={(event) => {
          event.preventDefault();
          close();
        }}
      >
        <div className="panel-heading">
          <div>
            <p className="eyebrow">{t("profiles.import.eyebrow")}</p>
            <h2>
              {preview
                ? t("profiles.import.previewTitle")
                : t("profiles.import.title")}
            </h2>
          </div>
          <button type="button" onClick={close}>
            {t("common.close")}
          </button>
        </div>

        {errorCode && (
          <p className="callout error" role="alert">
            {t(`errors.${errorCode}`, { defaultValue: t("errors.unknown") })}
          </p>
        )}

        {!preview ? (
          <>
            <div className="import-tabs" role="tablist">
              {(["url", "text", "clipboard", "file"] as Tab[]).map((value) => (
                <button
                  key={value}
                  className={tab === value ? "active" : ""}
                  role="tab"
                  aria-selected={tab === value}
                  onClick={() => setTab(value)}
                >
                  {t(`profiles.import.tabs.${value}`)}
                </button>
              ))}
            </div>
            {tab === "url" && (
              <label>
                {t("profiles.import.urlLabel")}
                <input
                  type="url"
                  value={input}
                  maxLength={4096}
                  onChange={(event) => setInput(event.target.value)}
                  placeholder="https://example.com/subscription"
                />
              </label>
            )}
            {tab === "text" && (
              <label>
                {t("profiles.import.textLabel")}
                <textarea
                  value={input}
                  maxLength={10485760}
                  rows={8}
                  onChange={(event) => setInput(event.target.value)}
                />
              </label>
            )}
            {tab === "clipboard" && (
              <button
                className="import-drop-zone"
                type="button"
                onClick={() => void readClipboard()}
              >
                {t("profiles.import.readClipboard")}
              </button>
            )}
            {tab === "file" && (
              <button
                className="import-drop-zone"
                type="button"
                onClick={() => void inspectFile()}
              >
                {t("profiles.import.chooseOrDrop")}
              </button>
            )}
            {(tab === "url" || tab === "text") && (
              <div className="actions">
                <button
                  className="primary"
                  disabled={working || !input.trim()}
                  onClick={() =>
                    void inspectText(
                      input,
                      tab === "url" ? "subscription_url" : "clipboard",
                    )
                  }
                >
                  {working ? t("common.working") : t("profiles.import.preview")}
                </button>
              </div>
            )}
            {schemeStatus && schemeStatus.clash_owner !== "unavailable" && (
              <div className="import-scheme-row">
                <span>
                  {t("profiles.import.schemeStatus", {
                    owner: t(
                      `profiles.import.schemeOwner.${schemeStatus.clash_owner}`,
                    ),
                  })}
                </span>
                <button
                  disabled={working}
                  onClick={() => void toggleClashScheme()}
                >
                  {schemeStatus.clash_owner === "clasht"
                    ? t("profiles.import.releaseClashScheme")
                    : t("profiles.import.claimClashScheme")}
                </button>
              </div>
            )}
          </>
        ) : (
          <div className="import-preview">
            <label>
              {t("profiles.name")}
              <input
                value={name}
                maxLength={80}
                onChange={(event) => setName(event.target.value)}
              />
            </label>
            <div className="import-preview-summary">
              <strong>
                {t("profiles.import.nodeCount", { count: preview.node_count })}
              </strong>
              <span>
                {preview.protocol_counts
                  .map(({ protocol, count }) => `${protocol} × ${count}`)
                  .join(" · ")}
              </span>
            </div>
            {preview.duplicate && (
              <label className="callout warning">
                <input
                  type="checkbox"
                  checked={allowDuplicate}
                  onChange={(event) => setAllowDuplicate(event.target.checked)}
                />
                {t("profiles.import.duplicate", {
                  name: preview.duplicate.profile_name,
                })}
              </label>
            )}
            <p className="import-safety-note">
              {t("profiles.import.safetyNote")}
            </p>
            <div className="actions">
              <button type="button" onClick={close}>
                {t("profiles.cancel")}
              </button>
              <button
                className="primary"
                disabled={
                  working ||
                  !name.trim() ||
                  (!!preview.duplicate && !allowDuplicate)
                }
                onClick={() => void submit()}
              >
                {working ? t("common.working") : t("profiles.import.confirm")}
              </button>
            </div>
          </div>
        )}
      </dialog>
    </section>
  );
}
