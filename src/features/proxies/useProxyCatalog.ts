import { useCallback, useEffect, useRef, useState } from "react";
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
  const delayListeners = useRef<Promise<string | null> | null>(null);
  const startingBatch = useRef<Map<string, number | "finished"> | null>(null);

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
    const delaySubscriptions = [
      onDelayProgress((progress) => {
        if (disposed) return;
        const earlyProgress = startingBatch.current?.get(progress.job_id);
        if (earlyProgress !== "finished") {
          startingBatch.current?.set(
            progress.job_id,
            Math.max(earlyProgress ?? 0, progress.completed),
          );
        }
        pending[progress.node] = progress;
        if (frame === null) frame = window.requestAnimationFrame(flushProgress);
      }),
      onDelayFinished((event) => {
        if (disposed) return;
        startingBatch.current?.set(event.job_id, "finished");
        flushProgress();
        setActiveJob((current) =>
          current?.id === event.job_id ? null : current,
        );
        void refresh();
      }),
    ];
    delayListeners.current = Promise.all(delaySubscriptions).then(
      () => null,
      (error: unknown) => normalizeCommandError(error).code,
    );
    const subscriptions = [
      onProxyCatalogChanged(() => void refresh()),
      ...delaySubscriptions,
    ].map((subscription) =>
      subscription.catch((error) => {
        if (!disposed) setErrorCode(normalizeCommandError(error).code);
        return () => undefined;
      }),
    );
    void Promise.resolve().then(refresh);
    return () => {
      disposed = true;
      delayListeners.current = null;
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
      const listeners = delayListeners.current;
      if (!catalog || activeJob || startingBatch.current || !listeners) return;
      // The worker can emit progress and finish before the invoke reply.
      const earlyJobs = new Map<string, number | "finished">();
      startingBatch.current = earlyJobs;
      setErrorCode(null);
      try {
        const listenerError = await listeners;
        if (delayListeners.current !== listeners) return;
        if (listenerError) {
          setErrorCode(listenerError);
          return;
        }
        setDelayResults({});
        const job = await startDelayTest(catalog.profile_id, group);
        const completed = earlyJobs.get(job.job_id);
        if (completed !== "finished") {
          setActiveJob({
            id: job.job_id,
            completed: completed ?? 0,
            total: job.total,
          });
        }
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
      } finally {
        startingBatch.current = null;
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
