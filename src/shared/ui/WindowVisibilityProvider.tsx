import {
  createContext,
  useContext,
  useEffect,
  useState,
  type PropsWithChildren,
} from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const VisibilityContext = createContext(true);

export function WindowVisibilityProvider({ children }: PropsWithChildren) {
  const [visible, setVisible] = useState(true);
  useEffect(() => {
    let disposed = false;
    let changed = false;
    let unlisten: (() => void) | undefined;
    const updateDocument = () => setVisible(!document.hidden);
    if (isTauri()) {
      void listen<boolean>("app://window-visibility-changed", ({ payload }) => {
        changed = true;
        if (!disposed) setVisible(payload);
      })
        .then(async (stop) => {
          if (disposed) {
            stop();
            return;
          }
          unlisten = stop;
          const value = await invoke<boolean>("get_window_visibility");
          if (!disposed && !changed) setVisible(value);
        })
        .catch(() => undefined);
    } else {
      updateDocument();
      document.addEventListener("visibilitychange", updateDocument);
    }
    return () => {
      disposed = true;
      unlisten?.();
      document.removeEventListener("visibilitychange", updateDocument);
    };
  }, []);
  return (
    <VisibilityContext.Provider value={visible}>
      {children}
    </VisibilityContext.Provider>
  );
}

export const useWindowVisible = () => useContext(VisibilityContext);
