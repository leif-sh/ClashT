import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ThemeMode = "system" | "light" | "dark";
export type Language = "zh-CN" | "en";

export interface AppSettings {
  version: number;
  theme: ThemeMode;
  language: Language;
  start_core_on_launch: boolean;
  close_to_tray: boolean;
}

export const defaultAppSettings: AppSettings = {
  version: 1,
  theme: "system",
  language: "zh-CN",
  start_core_on_launch: false,
  close_to_tray: true,
};

export function getAppSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_app_settings");
}

export function updateAppSettings(settings: AppSettings): Promise<AppSettings> {
  return invoke<AppSettings>("update_app_settings", { settings });
}

export function onAppSettingsChanged(
  handler: (settings: AppSettings) => void,
): Promise<UnlistenFn> {
  return listen<AppSettings>("app://settings-changed", (event) => {
    handler(event.payload);
  });
}
