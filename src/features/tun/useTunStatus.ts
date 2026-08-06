import { useCallback, useEffect, useState } from "react";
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

export function useTunStatus() {
  const [status, setStatus] = useState(initialStatus);
  const [loading, setLoading] = useState(true);
  const [operation, setOperation] = useState<string | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setStatus(await getTunStatus());
      setErrorCode(null);
    } catch (error) {
      setErrorCode(normalizeCommandError(error).code);
      setStatus((current) => ({
        ...current,
        component: "install_corrupt",
        phase: "disabled",
        service_version: null,
        protocol_version: null,
      }));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let disposed = false;
    void getTunStatus()
      .then((next) => {
        if (!disposed) {
          setStatus(next);
          setErrorCode(null);
        }
      })
      .catch((error) => {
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
      })
      .finally(() => {
        if (!disposed) setLoading(false);
      });
    const subscription = onTunStatusChanged(() => {
      if (!disposed) void refresh();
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
    return () => {
      disposed = true;
      void subscription.then((unlisten) => unlisten());
    };
  }, [refresh]);

  const run = useCallback(
    async <T>(
      name: string,
      action: () => Promise<T>,
      applyResult?: (result: T) => void,
    ) => {
      setOperation(name);
      setErrorCode(null);
      try {
        const result = await action();
        await refresh();
        applyResult?.(result);
        return true;
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
        await refresh();
        return false;
      } finally {
        setOperation(null);
      }
    },
    [refresh],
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
