import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type PropsWithChildren,
} from "react";
import i18n from "../i18n";
import {
  defaultAppSettings,
  getAppSettings,
  onAppSettingsChanged,
  updateAppSettings,
  type AppSettings,
} from "../api/settings";
import { normalizeCommandError, type CommandError } from "../api/errors";

interface AppSettingsContextValue {
  settings: AppSettings;
  loading: boolean;
  error: CommandError | null;
  update: (patch: Partial<AppSettings>) => Promise<boolean>;
}

const AppSettingsContext = createContext<AppSettingsContextValue | null>(null);

function applyLanguage(settings: AppSettings) {
  if (i18n.language !== settings.language) {
    void i18n.changeLanguage(settings.language);
  }
}

export function AppSettingsProvider({ children }: PropsWithChildren) {
  const [settings, setSettings] = useState(defaultAppSettings);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<CommandError | null>(null);

  useEffect(() => {
    let disposed = false;
    let unsubscribe: (() => void) | undefined;

    void getAppSettings()
      .then((value) => {
        if (!disposed) {
          setSettings(value);
          applyLanguage(value);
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

    void onAppSettingsChanged((value) => {
      setSettings(value);
      applyLanguage(value);
    })
      .then((stopListening) => {
        if (disposed) {
          stopListening();
        } else {
          unsubscribe = stopListening;
        }
      })
      .catch((reason) => {
        if (!disposed) {
          setError(normalizeCommandError(reason));
        }
      });

    return () => {
      disposed = true;
      unsubscribe?.();
    };
  }, []);

  const update = useCallback(
    async (patch: Partial<AppSettings>) => {
      setError(null);
      try {
        const value = await updateAppSettings({ ...settings, ...patch });
        setSettings(value);
        applyLanguage(value);
        return true;
      } catch (reason) {
        setError(normalizeCommandError(reason));
        return false;
      }
    },
    [settings],
  );

  const value = useMemo(
    () => ({ settings, loading, error, update }),
    [settings, loading, error, update],
  );

  return (
    <AppSettingsContext.Provider value={value}>
      {children}
    </AppSettingsContext.Provider>
  );
}

export function useAppSettings(): AppSettingsContextValue {
  const context = useContext(AppSettingsContext);
  if (!context) {
    throw new Error("useAppSettings must be used within AppSettingsProvider");
  }
  return context;
}
