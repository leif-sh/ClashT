import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getAutostartStatus,
  setAutostartEnabled,
} from "../../shared/api/autostart";
import {
  normalizeCommandError,
  type CommandError,
} from "../../shared/api/errors";
import { SwitchControl } from "../../shared/ui/SwitchControl";

export function AutostartSetting() {
  const { t } = useTranslation();
  const [enabled, setEnabled] = useState(false);
  const [statusKnown, setStatusKnown] = useState(false);
  const [loading, setLoading] = useState(true);
  const [updating, setUpdating] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);

  useEffect(() => {
    let disposed = false;
    void getAutostartStatus()
      .then((status) => {
        if (!disposed) {
          setEnabled(status.enabled);
          setStatusKnown(true);
          setError(null);
        }
      })
      .catch((reason) => {
        if (!disposed) {
          setError(normalizeCommandError(reason));
        }
      })
      .finally(() => {
        if (!disposed) {
          setLoading(false);
        }
      });

    return () => {
      disposed = true;
    };
  }, []);

  const update = async (nextEnabled: boolean) => {
    setUpdating(true);
    setError(null);
    try {
      const status = await setAutostartEnabled(nextEnabled);
      setEnabled(status.enabled);
    } catch (reason) {
      setError(normalizeCommandError(reason));
    } finally {
      setUpdating(false);
    }
  };

  return (
    <>
      {error ? (
        <p className="callout error" role="alert">
          {t(`errors.${error.code}`, { defaultValue: error.message })}
        </p>
      ) : null}
      <div className="setting-row">
        <div>
          <h2>{t("settings.autostart")}</h2>
          <p>{t("settings.autostartDescription")}</p>
        </div>
        <SwitchControl
          checked={enabled}
          disabled={loading || updating || !statusKnown}
          label={t("settings.autostart")}
          onCheckedChange={(checked) => void update(checked)}
        />
      </div>
    </>
  );
}
