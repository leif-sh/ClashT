import type { PropsWithChildren } from "react";
import { HashRouter } from "react-router-dom";
import { AppSettingsProvider } from "../shared/settings/AppSettingsProvider";
import { ThemeProvider } from "../shared/theme/ThemeProvider";

export function AppProviders({ children }: PropsWithChildren) {
  return (
    <HashRouter>
      <AppSettingsProvider>
        <ThemeProvider>{children}</ThemeProvider>
      </AppSettingsProvider>
    </HashRouter>
  );
}
