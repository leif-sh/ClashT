import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import type { SubscriptionDownloadStrategy } from "../../shared/api/profiles";

interface Props {
  busy: boolean;
  onCreate: (
    name: string,
    url: string,
    interval: number,
    userAgent: string,
    strategy: SubscriptionDownloadStrategy,
  ) => Promise<unknown>;
  onImport: (name: string) => Promise<unknown>;
}

export function ProfileForm({ busy, onCreate, onImport }: Props) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [interval, setInterval] = useState(1440);
  const [strategy, setStrategy] =
    useState<SubscriptionDownloadStrategy>("prefer_proxy");

  async function submit(event: FormEvent) {
    event.preventDefault();
    const result = await onCreate(name, url, interval, "mihomo", strategy);
    if (result) {
      setName("");
      setUrl("");
    }
  }

  return (
    <form className="profile-form panel" onSubmit={submit}>
      <div className="panel-heading">
        <div>
          <p className="eyebrow">{t("profiles.addEyebrow")}</p>
          <h2>{t("profiles.addTitle")}</h2>
        </div>
      </div>
      <label>
        {t("profiles.name")}
        <input
          value={name}
          maxLength={80}
          required
          onChange={(event) => setName(event.target.value)}
        />
      </label>
      <label>
        {t("profiles.url")}
        <input
          value={url}
          type="url"
          maxLength={2048}
          required
          placeholder="https://example.com/subscription"
          onChange={(event) => setUrl(event.target.value)}
        />
      </label>
      {url.toLowerCase().startsWith("http://") && (
        <p className="callout warning" role="status">
          {t("profiles.httpWarning")}
        </p>
      )}
      <label>
        {t("profiles.interval")}
        <input
          value={interval}
          type="number"
          min={15}
          max={10080}
          required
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
      <div className="actions">
        <button className="primary" disabled={busy} type="submit">
          {t("profiles.addSubscription")}
        </button>
        <button
          disabled={busy || name.trim().length === 0}
          type="button"
          onClick={() => void onImport(name)}
        >
          {t("profiles.importLocal")}
        </button>
      </div>
    </form>
  );
}
