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
  disableSystemProxy,
  enableSystemProxy,
  getNetworkStatus,
  onNetworkSettingsChanged,
  onRoutingPolicyChanged,
  onSystemProxyStatusChanged,
  setAllowLan,
  setRoutingPolicy,
  updateProxyBypass,
  type NetworkStatus,
  type RoutingPolicy,
} from "../../shared/api/network";
import { normalizeCommandError } from "../../shared/api/errors";

const initialStatus: NetworkStatus = {
  routing_policy: "smart",
  effective_core_mode: "rule",
  global_proxy_available: false,
  allow_lan: false,
  bypass: [],
  system_proxy: { state: "disabled", enabled: false },
};

function useNetworkStatusState() {
  const [status, setStatus] = useState(initialStatus);
  const [loading, setLoading] = useState(true);
  const [operation, setOperation] = useState<string | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);

  const queue = useMemo(
    () =>
      createRefreshQueue(
        getNetworkStatus,
        (value) => {
          setStatus(value);
          setErrorCode(null);
        },
        (error) => {
          setErrorCode(normalizeCommandError(error).code);
        },
        () => setLoading(false),
      ),
    [],
  );
  const refresh = useCallback(() => queue.refresh(), [queue]);

  useEffect(() => {
    queue.activate();
    let disposed = false;
    const subscriptions: Promise<() => void>[] = [];
    const capture = (subscription: Promise<() => void>) => {
      subscriptions.push(
        subscription.catch((error) => {
          if (!disposed) setErrorCode(normalizeCommandError(error).code);
          return () => undefined;
        }),
      );
    };
    capture(
      onNetworkSettingsChanged((value) => {
        if (!disposed) {
          queue.invalidate();
          setStatus(value);
        }
      }),
    );
    capture(
      onRoutingPolicyChanged((value) => {
        if (!disposed) {
          queue.invalidate();
          setStatus(value);
        }
      }),
    );
    capture(
      onSystemProxyStatusChanged((systemProxy) => {
        if (disposed) return;
        queue.invalidate();
        void refresh();
        setStatus((current) => ({
          ...current,
          system_proxy: systemProxy,
        }));
      }),
    );
    void Promise.all(subscriptions).then(() => {
      if (!disposed) void refresh();
    });
    return () => {
      queue.cancel();
      disposed = true;
      void Promise.all(subscriptions).then((unlisteners) => {
        unlisteners.forEach((unlisten) => unlisten());
      });
    };
  }, [queue, refresh]);

  const run = useCallback(
    async (name: string, action: () => Promise<NetworkStatus>) => {
      setOperation(name);
      setErrorCode(null);
      try {
        queue.invalidate();
        setStatus(await action());
        queue.invalidate();
        return true;
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
        return false;
      } finally {
        setOperation(null);
      }
    },
    [queue],
  );

  const toggleSystemProxy = useCallback(async () => {
    setOperation("systemProxy");
    setErrorCode(null);
    try {
      queue.invalidate();
      const systemProxy =
        status.system_proxy.state === "managed"
          ? await disableSystemProxy()
          : await enableSystemProxy();
      queue.invalidate();
      setStatus((current) => ({ ...current, system_proxy: systemProxy }));
      return true;
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
      return false;
    } finally {
      setOperation(null);
    }
  }, [queue, status.system_proxy.state]);

  return {
    status,
    loading,
    operation,
    errorCode,
    refresh,
    setPolicy: (policy: RoutingPolicy) =>
      run("routingPolicy", () => setRoutingPolicy(policy)),
    setLan: (enabled: boolean, confirmed: boolean) =>
      run("lan", () => setAllowLan(enabled, confirmed)),
    saveBypass: (bypass: string[]) =>
      run("bypass", () => updateProxyBypass(bypass)),
    toggleSystemProxy,
  };
}

const StatusContext = createContext<ReturnType<
  typeof useNetworkStatusState
> | null>(null);
export function NetworkStatusProvider({ children }: PropsWithChildren) {
  const value = useNetworkStatusState();
  return createElement(StatusContext.Provider, { value }, children);
}
export function useNetworkStatus() {
  const value = useContext(StatusContext);
  if (!value)
    throw new Error("useNetworkStatus requires NetworkStatusProvider");
  return value;
}
