import { useCallback, useEffect, useState } from "react";
import {
  getCoreStatus,
  initialCoreStatus,
  onCoreStatusChanged,
  restartCore,
  startCore,
  stopCore,
  type CoreStatus,
} from "../../shared/api/core";
import {
  normalizeCommandError,
  type CommandError,
} from "../../shared/api/errors";

type CoreOperation = "start" | "stop" | "restart";

export function useCoreStatus() {
  const [status, setStatus] = useState<CoreStatus>(initialCoreStatus);
  const [error, setError] = useState<CommandError | null>(null);
  const [loading, setLoading] = useState(true);
  const [operation, setOperation] = useState<CoreOperation | null>(null);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setStatus(await getCoreStatus());
      setError(null);
    } catch (reason) {
      setError(normalizeCommandError(reason));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let disposed = false;
    let unsubscribe: (() => void) | undefined;

    void getCoreStatus()
      .then((nextStatus) => {
        if (!disposed) {
          setStatus(nextStatus);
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

    void onCoreStatusChanged(setStatus)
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

  const run = useCallback(async (nextOperation: CoreOperation) => {
    setOperation(nextOperation);
    setError(null);

    try {
      const nextStatus =
        nextOperation === "start"
          ? await startCore()
          : nextOperation === "stop"
            ? await stopCore()
            : await restartCore();
      setStatus(nextStatus);
    } catch (reason) {
      setError(normalizeCommandError(reason));
    } finally {
      setOperation(null);
    }
  }, []);

  return { status, error, loading, operation, refresh, run };
}
