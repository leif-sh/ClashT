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
import { normalizeCommandError } from "../../shared/api/errors";
import {
  disableTun,
  enableTun,
  getTunStatus,
  onTunStatusChanged,
  repairTun,
  type EnableTunInput,
  type TunStatus,
} from "../../shared/api/tun";

const initialStatus: TunStatus = {
  component: "ready",
  phase: "disabled",
  service_version: null,
  protocol_version: null,
  strict_route: false,
  fallback_to_system_proxy: true,
  core_owner: "local",
  last_healthy_at: null,
  recovery_attempts: 0,
  routing_assets_version: null,
};

function useTunStatusState() {
  const [status, setStatus] = useState(initialStatus);
  const [loading, setLoading] = useState(true);
  const [operation, setOperation] = useState<string | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);

  const queue = useMemo(
    () =>
      createRefreshQueue(
        getTunStatus,
        (value) => {
          setStatus(value);
          setErrorCode(null);
        },
        (error) => {
          setErrorCode(normalizeCommandError(error).code);
          setStatus((current) => ({
            ...current,
            component: "install_corrupt",
            phase: "disabled",
            service_version: null,
            protocol_version: null,
          }));
        },
        () => setLoading(false),
      ),
    [],
  );
  const refresh = useCallback(() => queue.refresh(), [queue]);

  useEffect(() => {
    queue.activate();
    let disposed = false;
    const subscription = onTunStatusChanged(() => {
      if (!disposed) {
        queue.invalidate();
        void refresh();
      }
    }).catch((error) => {
      if (!disposed) {
        setErrorCode(normalizeCommandError(error).code);
        setStatus((current) => ({
          ...current,
          component: "install_corrupt",
          phase: "disabled",
          service_version: null,
          protocol_version: null,
        }));
      }
      return () => undefined;
    });
    void subscription.then(() => {
      if (!disposed) void refresh();
    });
    return () => {
      queue.cancel();
      disposed = true;
      void subscription.then((unlisten) => unlisten());
    };
  }, [queue, refresh]);

  useEffect(() => {
    if (status.phase !== "preparing" && status.phase !== "recovering") return;
    const interval = window.setInterval(() => void refresh(), 1_000);
    return () => window.clearInterval(interval);
  }, [refresh, status.phase]);

  const run = useCallback(
    async <T>(
      name: string,
      action: () => Promise<T>,
      applyResult?: (result: T) => void,
    ) => {
      setOperation(name);
      setErrorCode(null);
      try {
        queue.invalidate();
        const result = await action();
        queue.invalidate();
        await refresh();
        applyResult?.(result);
        queue.invalidate();
        return true;
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
        await refresh();
        return false;
      } finally {
        setOperation(null);
      }
    },
    [queue, refresh],
  );

  return {
    status,
    loading,
    operation,
    errorCode,
    refresh,
    enable: (input: EnableTunInput) =>
      run(
        "enable",
        () => enableTun(input),
        (transition) => {
          setStatus((current) => ({
            ...current,
            component: transition.recovery_required
              ? "repair_required"
              : "running",
            phase: transition.recovery_required
              ? "recovery_required"
              : transition.phase === "enabled"
                ? "running"
                : "preparing",
            core_owner:
              transition.phase === "enabled" ? "service" : current.core_owner,
          }));
        },
      ),
    disable: () => run("disable", disableTun),
    repair: () => run("repair", repairTun),
  };
}

const StatusContext = createContext<ReturnType<
  typeof useTunStatusState
> | null>(null);
export function TunStatusProvider({ children }: PropsWithChildren) {
  const value = useTunStatusState();
  return createElement(StatusContext.Provider, { value }, children);
}
export function useTunStatus() {
  const value = useContext(StatusContext);
  if (!value) throw new Error("useTunStatus requires TunStatusProvider");
  return value;
}
