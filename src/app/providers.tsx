import { WindowVisibilityProvider } from "../shared/ui/WindowVisibilityProvider";
import { NetworkStatusProvider } from "../features/network/useNetworkStatus";
import { TunStatusProvider } from "../features/tun/useTunStatus";
import { CoreStatusProvider } from "../features/core-status/useCoreStatus";
import type { PropsWithChildren } from "react";
import { HashRouter } from "react-router-dom";
import { AppSettingsProvider } from "../shared/settings/AppSettingsProvider";
import { ThemeProvider } from "../shared/theme/ThemeProvider";
import { UpdateProvider } from "../features/updates/UpdateProvider";

export function AppProviders({ children }: PropsWithChildren) {
  return (
    <HashRouter>
      <AppSettingsProvider>
        <ThemeProvider>
          <WindowVisibilityProvider>
            <UpdateProvider>
              <NetworkStatusProvider>
                <TunStatusProvider>
                  <CoreStatusProvider>{children}</CoreStatusProvider>
                </TunStatusProvider>
              </NetworkStatusProvider>
            </UpdateProvider>
          </WindowVisibilityProvider>
        </ThemeProvider>
      </AppSettingsProvider>
    </HashRouter>
  );
}
