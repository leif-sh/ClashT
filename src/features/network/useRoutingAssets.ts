import { useCallback, useEffect, useState } from "react";
import { normalizeCommandError } from "../../shared/api/errors";
import {
  checkRoutingAssetUpdate,
  getRoutingAssetStatus,
  onRoutingAssetStatusChanged,
  restoreBundledRoutingAssets,
  type RoutingAssetStatus,
} from "../../shared/api/routing";

export function useRoutingAssets() {
  const [status, setStatus] = useState<RoutingAssetStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [operation, setOperation] = useState<"check" | "restore" | null>(null);
  const [errorCode, setErrorCode] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void getRoutingAssetStatus()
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
    void onRoutingAssetStatusChanged((next) => {
      if (!disposed) setStatus(next);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const run = useCallback(
    async (
      kind: "check" | "restore",
      action: () => Promise<RoutingAssetStatus>,
    ) => {
      setOperation(kind);
      setErrorCode(null);
      try {
        setStatus(await action());
      } catch (error) {
        setErrorCode(normalizeCommandError(error).code);
      } finally {
        setOperation(null);
      }
    },
    [],
  );

  return {
    status,
    loading,
    operation,
    errorCode,
    check: () => run("check", checkRoutingAssetUpdate),
    restore: () => run("restore", restoreBundledRoutingAssets),
  };
}
