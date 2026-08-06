import { useCallback, useEffect, useState } from "react";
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

export function useNetworkStatus() {
  const [status, setStatus] = useState(initialStatus);
  const [loading, setLoading] = useState(true);
  const [operation, setOperation] = useState<string | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setStatus(await getNetworkStatus());
      setErrorCode(null);
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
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
    void getNetworkStatus()
      .then((next) => {
        if (!disposed) {
          setStatus(next);
          setErrorCode(null);
        }
      })
      .catch((error) => {
        if (!disposed) setErrorCode(normalizeCommandError(error).code);
      })
      .finally(() => {
        if (!disposed) setLoading(false);
      });
    capture(onNetworkSettingsChanged(setStatus));
    capture(onRoutingPolicyChanged(setStatus));
    capture(
      onSystemProxyStatusChanged((systemProxy) => {
        setStatus((current) => ({
          ...current,
          system_proxy: systemProxy,
        }));
      }),
    );
    return () => {
      disposed = true;
      void Promise.all(subscriptions).then((unlisteners) => {
        unlisteners.forEach((unlisten) => unlisten());
      });
    };
  }, [refresh]);

  const run = useCallback(
    async (name: string, action: () => Promise<NetworkStatus>) => {
      setOperation(name);
      setErrorCode(null);
      try {
        setStatus(await action());
        return true;
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
        return false;
      } finally {
        setOperation(null);
      }
    },
    [],
  );

  const toggleSystemProxy = useCallback(async () => {
    setOperation("systemProxy");
    setErrorCode(null);
    try {
      const systemProxy =
        status.system_proxy.state === "managed"
          ? await disableSystemProxy()
          : await enableSystemProxy();
      setStatus((current) => ({ ...current, system_proxy: systemProxy }));
      return true;
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
      return false;
    } finally {
      setOperation(null);
    }
  }, [status.system_proxy.state]);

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
