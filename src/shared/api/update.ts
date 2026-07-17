import { invoke } from "@tauri-apps/api/core";

export interface PreparedUpdateInstall {
  version: string;
  core_was_running: boolean;
  proxy_intended: boolean;
}

export function prepareUpdateInstall(
  version: string,
): Promise<PreparedUpdateInstall> {
  return invoke<PreparedUpdateInstall>("prepare_update_install", { version });
}

export function abortUpdateInstall(): Promise<void> {
  return invoke<void>("abort_update_install");
}
