import { invoke } from "@tauri-apps/api/core";

export interface AppInfo {
  name: string;
  version: string;
  stage: "stage_6";
  core_installed: boolean;
  core_version: string | null;
  system: {
    name: string;
    version: string | null;
    architecture: string;
  };
  controller_secret_ready: boolean;
}

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("get_app_info");
}
