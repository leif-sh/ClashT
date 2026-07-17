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
          <UpdateProvider>{children}</UpdateProvider>
        </ThemeProvider>
      </AppSettingsProvider>
    </HashRouter>
  );
}
