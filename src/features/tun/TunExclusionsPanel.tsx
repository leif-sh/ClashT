import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { normalizeCommandError } from "../../shared/api/errors";
import {
  applyTunExclusions,
  getTunExclusions,
  previewTunExclusions,
  revealTunProcessRule,
  type ProcessMatcherKind,
  type TunExclusionSettings,
  type TunProcessDirectRuleInput,
} from "../../shared/api/tun";

interface RuleDraft extends TunProcessDirectRuleInput {
  displayValue: string;
  revealed: boolean;
}

const presets = {
  lan: ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"],
  wsl: ["172.16.0.0/12"],
  hyperv: ["172.16.0.0/12"],
} as const;

function drafts(settings: TunExclusionSettings): RuleDraft[] {
  return settings.process_direct_rules.map((rule) => ({
    id: rule.id,
    enabled: rule.enabled,
    kind: rule.kind,
    displayValue: rule.display_value,
    revealed: rule.revealed,
    value: rule.kind === "name" ? rule.display_value : undefined,
  }));
}

export function TunExclusionsPanel() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<TunExclusionSettings>();
  const [cidrs, setCidrs] = useState("");
  const [rules, setRules] = useState<RuleDraft[]>([]);
  const [processName, setProcessName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const [notice, setNotice] = useState<string>();
  const cidrValues = useMemo(
    () =>
      cidrs
        .split(/\r?\n/)
        .map((value) => value.trim())
        .filter(Boolean),
    [cidrs],
  );

  function adopt(next: TunExclusionSettings) {
    setSettings(next);
    setCidrs(next.route_exclude_cidrs.join("\n"));
    setRules(drafts(next));
  }

  const load = useCallback(async () => {
    setBusy(true);
    setError(undefined);
    setNotice(undefined);
    try {
      adopt(await getTunExclusions());
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    void Promise.resolve().then(load);
  }, [load]);

  function request(): Parameters<typeof applyTunExclusions>[0] | undefined {
    if (!settings) return undefined;
    return {
      revision: settings.revision,
      route_exclude_cidrs: cidrValues,
      process_direct_rules: rules.map(({ id, enabled, kind, value }) => ({
        id,
        enabled,
        kind,
        ...(value === undefined ? {} : { value }),
      })),
      confirmed: false,
    };
  }

  async function preview() {
    const input = request();
    if (!input) return;
    setBusy(true);
    setError(undefined);
    setNotice(undefined);
    try {
      const result = await previewTunExclusions(input);
      setCidrs(result.route_exclude_cidrs.join("\n"));
      setNotice(
        result.warnings.length
          ? t("tun.exclusions.normalized")
          : t("tun.exclusions.valid"),
      );
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }

  async function save() {
    const input = request();
    if (!input) return;
    if (
      input.route_exclude_cidrs.length > 0 &&
      !window.confirm(t("tun.exclusions.confirm"))
    )
      return;
    setBusy(true);
    setError(undefined);
    setNotice(undefined);
    try {
      adopt(await applyTunExclusions({ ...input, confirmed: true }));
      setNotice(t("tun.exclusions.saved"));
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    } finally {
      setBusy(false);
    }
  }

  function addPreset(key: keyof typeof presets) {
    const next = new Set([...cidrValues, ...presets[key]]);
    setCidrs([...next].join("\n"));
  }

  function addRule(kind: ProcessMatcherKind, value: string) {
    const trimmed = value.trim();
    if (!trimmed) return;
    setRules((current) => [
      ...current,
      {
        id: crypto.randomUUID(),
        enabled: true,
        kind,
        value: trimmed,
        displayValue: trimmed,
        revealed: true,
      },
    ]);
  }

  async function chooseExecutable() {
    setError(undefined);
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "Executable", extensions: ["exe"] }],
      });
      if (typeof selected === "string") addRule("path", selected);
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    }
  }

  async function reveal(rule: RuleDraft) {
    try {
      const result = await revealTunProcessRule(rule.id);
      setRules((current) =>
        current.map((item) =>
          item.id === rule.id
            ? {
                ...item,
                value: result.value,
                displayValue: result.value,
                revealed: true,
              }
            : item,
        ),
      );
    } catch (cause) {
      setError(normalizeCommandError(cause).code);
    }
  }

  if (!settings) {
    if (error) {
      return (
        <section
          className="panel routing-section tun-exclusions"
          aria-busy={busy}
        >
          <div className="panel-heading">
            <div>
              <p className="eyebrow">TUN EXCLUSIONS</p>
              <h2>{t("tun.exclusions.title")}</h2>
            </div>
            <button type="button" disabled={busy} onClick={() => void load()}>
              {t("common.refresh")}
            </button>
          </div>
          <p className="callout error" role="alert">
            {t(`errors.${error}`, { defaultValue: t("errors.unknown") })}
          </p>
        </section>
      );
    }
    return (
      <section className="panel routing-section" role="status">
        {t("common.working")}
      </section>
    );
  }

  return (
    <section className="panel routing-section tun-exclusions" aria-busy={busy}>
      <div className="panel-heading">
        <div>
          <p className="eyebrow">TUN EXCLUSIONS</p>
          <h2>{t("tun.exclusions.title")}</h2>
          <p>{t("tun.exclusions.description")}</p>
        </div>
        <span
          className={`status-pill ${settings.active_in_tun ? "status-running" : "status-idle"}`}
        >
          <span aria-hidden="true" />
          {t(
            settings.active_in_tun
              ? "tun.exclusions.active"
              : "tun.exclusions.inactive",
          )}
        </span>
      </div>
      {error ? (
        <p className="callout error" role="alert">
          {t(`errors.${error}`, { defaultValue: t("errors.unknown") })}
        </p>
      ) : null}
      {notice ? (
        <p className="callout" role="status">
          {notice}
        </p>
      ) : null}
      <div className="tun-exclusion-grid">
        <div className="tun-exclusion-block">
          <h3>{t("tun.exclusions.networkTitle")}</h3>
          <p>{t("tun.exclusions.networkHelp")}</p>
          <div className="tun-preset-row">
            {(["lan", "wsl", "hyperv"] as const).map((key) => (
              <button
                type="button"
                className="button-secondary"
                key={key}
                onClick={() => addPreset(key)}
              >
                {t(`tun.exclusions.presets.${key}`)}
              </button>
            ))}
          </div>
          <label>
            {t("tun.exclusions.cidrs")}
            <textarea
              rows={6}
              value={cidrs}
              placeholder="192.168.0.0/16"
              onChange={(event) => setCidrs(event.target.value)}
            />
          </label>
        </div>
        <div className="tun-exclusion-block">
          <h3>{t("tun.exclusions.processTitle")}</h3>
          <p>{t("tun.exclusions.processHelp")}</p>
          <div className="tun-process-add">
            <input
              value={processName}
              placeholder="example.exe"
              onChange={(event) => setProcessName(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  addRule("name", processName);
                  setProcessName("");
                }
              }}
            />
            <button
              type="button"
              className="button-secondary"
              onClick={() => {
                addRule("name", processName);
                setProcessName("");
              }}
            >
              {t("tun.exclusions.addName")}
            </button>
            <button
              type="button"
              className="button-secondary"
              onClick={() => void chooseExecutable()}
            >
              {t("tun.exclusions.chooseFile")}
            </button>
          </div>
          <div className="tun-process-list">
            {rules.length === 0 ? (
              <p className="empty-state">{t("tun.exclusions.noProcesses")}</p>
            ) : (
              rules.map((rule) => (
                <div className="tun-process-rule" key={rule.id}>
                  <input
                    type="checkbox"
                    checked={rule.enabled}
                    aria-label={t("common.enabled")}
                    onChange={(event) =>
                      setRules((current) =>
                        current.map((item) =>
                          item.id === rule.id
                            ? { ...item, enabled: event.target.checked }
                            : item,
                        ),
                      )
                    }
                  />
                  <code title={rule.displayValue}>{rule.displayValue}</code>
                  {rule.kind === "path" && !rule.revealed ? (
                    <button
                      type="button"
                      className="button-quiet"
                      onClick={() => void reveal(rule)}
                    >
                      {t("tun.exclusions.reveal")}
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="button-quiet danger"
                    onClick={() =>
                      setRules((current) =>
                        current.filter((item) => item.id !== rule.id),
                      )
                    }
                  >
                    {t("routing.delete")}
                  </button>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
      <p className="tun-exclusion-note">
        {t(
          settings.active_in_tun
            ? "tun.exclusions.liveApply"
            : "tun.exclusions.nextEnable",
        )}
      </p>
      <div className="routing-actions">
        <button
          type="button"
          className="button-secondary"
          disabled={busy}
          onClick={() => void preview()}
        >
          {t("tun.exclusions.preview")}
        </button>
        <button
          type="button"
          className="button-primary"
          disabled={busy}
          onClick={() => void save()}
        >
          {busy ? t("common.working") : t("tun.exclusions.save")}
        </button>
      </div>
    </section>
  );
}
