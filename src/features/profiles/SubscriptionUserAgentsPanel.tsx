import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { defaultSubscriptionUserAgents } from "../../shared/api/settings";
import { useAppSettings } from "../../shared/settings/AppSettingsProvider";

export function SubscriptionUserAgentsPanel() {
  const { t } = useTranslation();
  const { settings, loading, error, update } = useAppSettings();
  const [draft, setDraft] = useState<string[] | null>(null);
  const [saving, setSaving] = useState(false);
  const [invalid, setInvalid] = useState(false);
  const [saved, setSaved] = useState(false);
  const entries = draft ?? settings.subscription_user_agents;
  const busy = loading || saving;
  const key = "settings.subscriptionUserAgents";

  function change(values: string[]) {
    setDraft(values);
    setInvalid(false);
    setSaved(false);
  }

  function move(index: number, offset: number) {
    const next = [...entries];
    [next[index], next[index + offset]] = [next[index + offset], next[index]];
    change(next);
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    if (saving) return;
    if (
      !entries.length ||
      new Set(entries).size !== entries.length ||
      entries.some(
        (value) =>
          !value.length ||
          [...value].length > 256 ||
          value !== value.trim() ||
          /[\p{Cc}]/u.test(value),
      )
    ) {
      setInvalid(true);
      return;
    }
    setSaving(true);
    try {
      if (await update({ subscription_user_agents: [...entries] })) {
        setDraft(null);
        setSaved(true);
      }
    } finally {
      setSaving(false);
    }
  }

  return (
    <form
      className="panel subscription-ua-panel"
      onSubmit={(event) => void save(event)}
      aria-label={t(`${key}.title`)}
    >
      <div className="panel-heading">
        <div>
          <h2>{t(`${key}.title`)}</h2>
          <p>{t(`${key}.description`)}</p>
        </div>
      </div>
      <fieldset disabled={busy}>
        <ol className="subscription-ua-list">
          {entries.map((value, index) => {
            const number = index + 1;
            return (
              <li key={index}>
                <label>
                  <span>{t(`${key}.priority`, { number })}</span>
                  <input
                    value={value}
                    maxLength={256}
                    onChange={(event) =>
                      change(
                        entries.map((entry, position) =>
                          position === index ? event.target.value : entry,
                        ),
                      )
                    }
                  />
                </label>
                <div className="actions">
                  <button
                    type="button"
                    disabled={index === 0}
                    aria-label={t(`${key}.up`, { number })}
                    onClick={() => move(index, -1)}
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    disabled={index === entries.length - 1}
                    aria-label={t(`${key}.down`, { number })}
                    onClick={() => move(index, 1)}
                  >
                    ↓
                  </button>
                  <button
                    type="button"
                    disabled={entries.length === 1}
                    aria-label={t(`${key}.remove`, { number })}
                    onClick={() =>
                      change(
                        entries.filter((_, position) => position !== index),
                      )
                    }
                  >
                    ×
                  </button>
                </div>
              </li>
            );
          })}
        </ol>
        <div className="actions">
          <button type="button" onClick={() => change([...entries, ""])}>
            {t(`${key}.add`)}
          </button>
          <button
            type="button"
            onClick={() => change([...defaultSubscriptionUserAgents])}
          >
            {t(`${key}.defaults`)}
          </button>
          <button className="primary" disabled={draft === null} type="submit">
            {t(`${key}.${saving ? "saving" : "save"}`)}
          </button>
        </div>
      </fieldset>
      {invalid && (
        <p className="callout error" role="alert">
          {t(`${key}.invalid`)}
        </p>
      )}
      {error && (
        <p className="callout error" role="alert">
          {t(`errors.${error.code}`, { defaultValue: error.message })}
        </p>
      )}
      {saved && <p role="status">{t(`${key}.saved`)}</p>}
    </form>
  );
}
