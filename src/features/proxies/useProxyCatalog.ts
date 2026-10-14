import { useCallback, useEffect, useState } from "react";
import { normalizeCommandError } from "../../shared/api/errors";
import {
  cancelDelayTest,
  getProxyCatalog,
  onDelayFinished,
  onDelayProgress,
  onProxyCatalogChanged,
  selectProxy,
  startDelayTest,
  testProxyDelay,
  type DelayProgress,
  type ProxyCatalog,
} from "../../shared/api/proxy";

export function useProxyCatalog() {
  const [catalog, setCatalog] = useState<ProxyCatalog | null>(null);
  const [loading, setLoading] = useState(true);
  const [errorCode, setErrorCode] = useState<string | null>(null);
  const [operation, setOperation] = useState<string | null>(null);
  const [activeJob, setActiveJob] = useState<{
    id: string;
    completed: number;
    total: number;
  } | null>(null);
  const [delayResults, setDelayResults] = useState<
    Record<string, DelayProgress>
  >({});

  const refresh = useCallback(async () => {
    try {
      setCatalog(await getProxyCatalog());
      setErrorCode(null);
    } catch (error) {
      setCatalog(null);
      setErrorCode(normalizeCommandError(error).code);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let disposed = false;
    let frame: number | null = null;
    let pending: Record<string, DelayProgress> = {};
    const flushProgress = () => {
      if (frame !== null) window.cancelAnimationFrame(frame);
      frame = null;
      const results = pending;
      pending = {};
      if (disposed || Object.keys(results).length === 0) return;
      setDelayResults((current) => ({ ...current, ...results }));
      setActiveJob((current) => {
        if (!current) return current;
        const completed = Math.max(
          current.completed,
          ...Object.values(results)
            .filter((result) => result.job_id === current.id)
            .map((result) => result.completed),
        );
        return { ...current, completed };
      });
    };
    const subscriptions = [
      onProxyCatalogChanged(() => void refresh()),
      onDelayProgress((progress) => {
        if (disposed) return;
        pending[progress.node] = progress;
        if (frame === null) frame = window.requestAnimationFrame(flushProgress);
      }),
      onDelayFinished((event) => {
        if (disposed) return;
        flushProgress();
        setActiveJob((current) =>
          current?.id === event.job_id ? null : current,
        );
        void refresh();
      }),
    ].map((subscription) =>
      subscription.catch((error) => {
        if (!disposed) setErrorCode(normalizeCommandError(error).code);
        return () => undefined;
      }),
    );
    void Promise.resolve().then(refresh);
    return () => {
      disposed = true;
      if (frame !== null) window.cancelAnimationFrame(frame);
      void Promise.all(subscriptions).then((unlisteners) => {
        unlisteners.forEach((unlisten) => unlisten());
      });
    };
  }, [refresh]);

  const select = useCallback(
    async (group: string, node: string) => {
      if (!catalog) return;
      setOperation(`select:${node}`);
      setErrorCode(null);
      try {
        await selectProxy(catalog.profile_id, group, node);
        await refresh();
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
      } finally {
        setOperation(null);
      }
    },
    [catalog, refresh],
  );

  const testOne = useCallback(
    async (node: string) => {
      if (!catalog) return;
      setOperation(`delay:${node}`);
      setErrorCode(null);
      try {
        const result = await testProxyDelay(catalog.profile_id, node);
        setDelayResults((current) => ({
          ...current,
          [node]: {
            ...result,
            job_id: "single",
            profile_id: catalog.profile_id,
            completed: 1,
            total: 1,
          },
        }));
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
      } finally {
        setOperation(null);
      }
    },
    [catalog],
  );

  const startBatch = useCallback(
    async (group: string | null) => {
      if (!catalog || activeJob) return;
      setErrorCode(null);
      setDelayResults({});
      try {
        const job = await startDelayTest(catalog.profile_id, group);
        setActiveJob({ id: job.job_id, completed: 0, total: job.total });
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
      }
    },
    [activeJob, catalog],
  );

  const cancelBatch = useCallback(async () => {
    if (!activeJob) return;
    try {
      await cancelDelayTest(activeJob.id);
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
    }
  }, [activeJob]);

  return {
    catalog,
    loading,
    errorCode,
    operation,
    activeJob,
    delayResults,
    refresh,
    select,
    testOne,
    startBatch,
    cancelBatch,
  };
}
