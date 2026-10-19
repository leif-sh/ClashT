import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ThemeMode = "system" | "light" | "dark";
export type Language = "zh-CN" | "en";

export const defaultSubscriptionUserAgents = [
  "mihomo/1.19.28",
  "clash-verge",
  "FLClash",
  "mihomo.party/v2.0.0 (clash.meta)",
  "ClashMeta",
];

export interface AppSettings {
  version: number;
  theme: ThemeMode;
  language: Language;
  start_core_on_launch: boolean;
  close_to_tray: boolean;
  subscription_user_agents: string[];
}

export const defaultAppSettings: AppSettings = {
  version: 2,
  theme: "system",
  language: "zh-CN",
  start_core_on_launch: false,
  close_to_tray: true,
  subscription_user_agents: defaultSubscriptionUserAgents,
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
