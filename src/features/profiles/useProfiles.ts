import { useCallback, useEffect, useState } from "react";
import {
  createSubscription,
  deleteProfile,
  importLocalProfile,
  listProfiles,
  onActiveProfileChanged,
  onProfileListChanged,
  onProfileOperationFailed,
  onProfileProgress,
  refreshProfile,
  renameProfile,
  switchProfile,
  updateSubscription,
  type Profile,
  type ProfileProgress,
  type SubscriptionDownloadStrategy,
} from "../../shared/api/profiles";
import { normalizeCommandError } from "../../shared/api/errors";

export function useProfiles() {
  const [profiles, setProfiles] = useState<Profile[]>([]);
  const [loading, setLoading] = useState(true);
  const [errorCode, setErrorCode] = useState<string | null>(null);
  const [errorDetail, setErrorDetail] = useState<string | null>(null);
  const [progress, setProgress] = useState<Record<string, ProfileProgress>>({});

  const load = useCallback(async () => {
    try {
      setProfiles(await listProfiles());
      setErrorCode(null);
      setErrorDetail(null);
    } catch (error) {
      const normalized = normalizeCommandError(error);
      setErrorCode(normalized.code);
      setErrorDetail(normalized.detail ?? null);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let disposed = false;
    const subscribe = (subscription: Promise<() => void>) =>
      subscription.catch((error) => {
        if (!disposed) {
          const normalized = normalizeCommandError(error);
          setErrorCode(normalized.code);
          setErrorDetail(normalized.detail ?? null);
        }
        return () => undefined;
      });
    void listProfiles()
      .then((records) => {
        if (!disposed) {
          setProfiles(records);
          setErrorCode(null);
          setErrorDetail(null);
        }
      })
      .catch((error) => {
        if (!disposed) {
          const normalized = normalizeCommandError(error);
          setErrorCode(normalized.code);
          setErrorDetail(normalized.detail ?? null);
        }
      })
      .finally(() => {
        if (!disposed) setLoading(false);
      });
    const subscriptions = [
      subscribe(onProfileListChanged(() => void load())),
      subscribe(
        onProfileProgress((event) => {
          const key = event.profile_id || "import";
          setProgress((current) => {
            const next = { ...current, [key]: event };
            if (event.profile_id) delete next.import;
            return next;
          });
        }),
      ),
      subscribe(
        onProfileOperationFailed((event) => {
          setErrorCode(event.code);
          setErrorDetail(event.detail ?? null);
          setProgress((current) => {
            const next = { ...current };
            delete next[event.profile_id || "import"];
            return next;
          });
        }),
      ),
      subscribe(
        onActiveProfileChanged((event) => {
          setProgress((current) => ({
            ...current,
            [event.profile_id]: {
              profile_id: event.profile_id,
              stage: "switched",
              percent: 100,
            },
          }));
          void load();
        }),
      ),
    ];
    return () => {
      disposed = true;
      void Promise.all(subscriptions).then((unlisteners) => {
        unlisteners.forEach((unlisten) => unlisten());
      });
    };
  }, [load]);

  const run = useCallback(
    async <T>(operation: () => Promise<T>): Promise<T | null> => {
      try {
        setErrorCode(null);
        setErrorDetail(null);
        const result = await operation();
        await load();
        return result;
      } catch (error) {
        const normalized = normalizeCommandError(error);
        setErrorCode(normalized.code);
        setErrorDetail(normalized.detail ?? null);
        return null;
      }
    },
    [load],
  );

  return {
    profiles,
    loading,
    errorCode,
    errorDetail,
    progress,
    reload: load,
    create: (
      name: string,
      sourceUrl: string,
      interval: number,
      userAgent: string,
      strategy: SubscriptionDownloadStrategy,
    ) =>
      run(() =>
        createSubscription({
          name,
          source_url: sourceUrl,
          user_agent: userAgent,
          subscription_download_strategy: strategy,
          update_interval_minutes: interval,
        }),
      ),
    importLocal: (name: string) => run(() => importLocalProfile(name)),
    rename: (id: string, name: string) => run(() => renameProfile(id, name)),
    update: (
      id: string,
      sourceUrl: string,
      interval: number,
      userAgent: string,
      strategy: SubscriptionDownloadStrategy,
    ) =>
      run(() =>
        updateSubscription({
          id,
          ...(sourceUrl ? { source_url: sourceUrl } : {}),
          user_agent: userAgent,
          subscription_download_strategy: strategy,
          update_interval_minutes: interval,
        }),
      ),
    refresh: (id: string) => run(() => refreshProfile(id)),
    switchActive: (id: string) => run(() => switchProfile(id)),
    remove: (id: string) => run(() => deleteProfile(id)),
  };
}
