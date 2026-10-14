import {
  createContext,
  createElement,
  useContext,
  useCallback,
  useEffect,
  useMemo,
  useState,
  type PropsWithChildren,
} from "react";
import { createRefreshQueue } from "../../shared/state/refreshQueue";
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

function useCoreStatusState() {
  const [status, setStatus] = useState<CoreStatus>(initialCoreStatus);
  const [error, setError] = useState<CommandError | null>(null);
  const [loading, setLoading] = useState(true);
  const [operation, setOperation] = useState<CoreOperation | null>(null);

  const queue = useMemo(
    () =>
      createRefreshQueue(
        getCoreStatus,
        (value) => {
          setStatus(value);
          setError(null);
        },
        (error) => {
          setError(normalizeCommandError(error));
        },
        () => setLoading(false),
      ),
    [],
  );
  const refresh = useCallback(() => queue.refresh(), [queue]);

  useEffect(() => {
    queue.activate();
    let disposed = false;
    let unsubscribe: (() => void) | undefined;

    void onCoreStatusChanged((value) => {
      if (!disposed) {
        queue.invalidate();
        setStatus(value);
      }
    })
      .then((stopListening) => {
        if (disposed) {
          stopListening();
        } else {
          unsubscribe = stopListening;
          void refresh();
        }
      })
      .catch((reason) => {
        if (!disposed) {
          setError(normalizeCommandError(reason));
          setLoading(false);
        }
      });

    return () => {
      queue.cancel();
      disposed = true;
      unsubscribe?.();
    };
  }, [queue, refresh]);

  const run = useCallback(
    async (nextOperation: CoreOperation) => {
      setOperation(nextOperation);
      setError(null);

      try {
        queue.invalidate();
        const nextStatus =
          nextOperation === "start"
            ? await startCore()
            : nextOperation === "stop"
              ? await stopCore()
              : await restartCore();
        queue.invalidate();
        setStatus(nextStatus);
      } catch (reason) {
        setError(normalizeCommandError(reason));
      } finally {
        setOperation(null);
      }
    },
    [queue],
  );

  return { status, error, loading, operation, refresh, run };
}

const StatusContext = createContext<ReturnType<
  typeof useCoreStatusState
> | null>(null);
export function CoreStatusProvider({ children }: PropsWithChildren) {
  const value = useCoreStatusState();
  return createElement(StatusContext.Provider, { value }, children);
}
export function useCoreStatus() {
  const value = useContext(StatusContext);
  if (!value) throw new Error("useCoreStatus requires CoreStatusProvider");
  return value;
}
