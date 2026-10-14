import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  type PropsWithChildren,
} from "react";
import {
  canStartUpdateCheck,
  initialUpdateState,
  updateReducer,
  type UpdateSource,
  type UpdateState,
} from "./updateMachine";
import {
  createUpdateService,
  mapUpdateError,
  type UpdateService,
} from "./updateService";

interface UpdateContextValue {
  state: UpdateState;
  checkForUpdates: () => Promise<void>;
  downloadUpdate: () => Promise<void>;
  installUpdate: () => Promise<void>;
}

interface UpdateProviderProps extends PropsWithChildren {
  service?: UpdateService;
  automaticCheck?: boolean;
}

const UpdateContext = createContext<UpdateContextValue | null>(null);
let automaticCheckStarted = false;

export function UpdateProvider({
  children,
  service: providedService,
  automaticCheck = true,
}: UpdateProviderProps) {
  const serviceRef = useRef<UpdateService | null>(null);
  serviceRef.current ??= providedService ?? createUpdateService();
  const service = serviceRef.current;
  const [state, dispatch] = useReducer(updateReducer, initialUpdateState);
  const stateRef = useRef(state);
  const operationRef = useRef(false);

  useLayoutEffect(() => {
    stateRef.current = state;
  }, [state]);

  const runCheck = useCallback(
    async (source: UpdateSource) => {
      if (operationRef.current || !canStartUpdateCheck(stateRef.current))
        return;
      operationRef.current = true;
      dispatch({ type: "checkStarted", source });
      try {
        const metadata = await service.check();
        dispatch(
          metadata
            ? { type: "checkAvailable", metadata }
            : { type: "checkCurrent", checkedAt: new Date().toISOString() },
        );
      } catch (error) {
        dispatch({
          type: "failed",
          operation: "check",
          publicCode: mapUpdateError(error),
          retryTarget: "check",
        });
      } finally {
        operationRef.current = false;
      }
    },
    [service],
  );

  useEffect(() => {
    if (!automaticCheck) return;
    let timeout: number | undefined;
    const afterPaint = () => {
      timeout = window.setTimeout(() => {
        if (!automaticCheckStarted) {
          automaticCheckStarted = true;
          void runCheck("automatic");
        }
      }, 0);
    };
    const frame =
      typeof window.requestAnimationFrame === "function"
        ? window.requestAnimationFrame(afterPaint)
        : undefined;
    if (frame === undefined) timeout = window.setTimeout(afterPaint, 16);
    return () => {
      if (frame !== undefined) window.cancelAnimationFrame(frame);
      window.clearTimeout(timeout);
    };
  }, [automaticCheck, runCheck]);

  const checkForUpdates = useCallback(() => runCheck("manual"), [runCheck]);

  const downloadUpdate = useCallback(async () => {
    const current = stateRef.current;
    const canDownload =
      current.status === "available" ||
      (current.status === "error" && current.retryTarget === "download");
    if (operationRef.current || !canDownload) return;
    operationRef.current = true;
    let started = false;
    try {
      await service.download((event) => {
        if (event.event === "Started") {
          started = true;
          dispatch({
            type: "downloadStarted",
            total: event.data.contentLength,
          });
        } else if (event.event === "Progress") {
          dispatch({
            type: "downloadProgress",
            chunkLength: event.data.chunkLength,
          });
        } else {
          dispatch({ type: "downloadFinished" });
        }
      });
      if (!started) {
        throw new Error("update_download_protocol_invalid");
      }
    } catch (error) {
      dispatch({
        type: "failed",
        operation: "download",
        publicCode: mapUpdateError(error),
        retryTarget: "download",
      });
    } finally {
      operationRef.current = false;
    }
  }, [service]);

  const installUpdate = useCallback(async () => {
    const current = stateRef.current;
    const canInstall =
      current.status === "ready" ||
      (current.status === "error" && current.retryTarget === "install");
    if (operationRef.current || !canInstall) return;
    operationRef.current = true;
    dispatch({ type: "prepareStarted" });
    try {
      await service.install(() => dispatch({ type: "installStarted" }));
    } catch (error) {
      dispatch({
        type: "failed",
        operation: "install",
        publicCode: mapUpdateError(error),
        retryTarget: "install",
      });
    } finally {
      operationRef.current = false;
    }
  }, [service]);

  const value = useMemo(
    () => ({ state, checkForUpdates, downloadUpdate, installUpdate }),
    [state, checkForUpdates, downloadUpdate, installUpdate],
  );

  return (
    <UpdateContext.Provider value={value}>{children}</UpdateContext.Provider>
  );
}

export function useUpdates(): UpdateContextValue {
  const context = useContext(UpdateContext);
  if (!context)
    throw new Error("useUpdates must be used within UpdateProvider");
  return context;
}

export function resetAutomaticUpdateCheckForTests() {
  automaticCheckStarted = false;
}
