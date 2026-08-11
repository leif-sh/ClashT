import { invoke } from "@tauri-apps/api/core";

export interface BackupRestorePreview {
  schema_version: number;
  app_version: string;
  created_at: string;
  profile_count: number;
  rule_count: number;
  setting_file_count: number;
  compatible: boolean;
  replaces: string[];
}

export interface WebDavSettings {
  schema_version: number;
  service_url: string;
  username: string;
  remote_directory: string;
  credential_target_id: string;
}

export interface WebDavSnapshot {
  name: string;
  size?: number;
  created_at?: string;
}

export const exportBackup = (destination: string, password: string) =>
  invoke("export_encrypted_backup", { destination, password });
export const previewBackup = (source: string, password: string) =>
  invoke<BackupRestorePreview>("preview_backup_restore", { source, password });
export const restoreBackup = (source: string, password: string) =>
  invoke("commit_backup_restore", { source, password, confirmed: true });
export const getWebDavSettings = () =>
  invoke<WebDavSettings | null>("get_webdav_settings");
export const saveWebDavSettings = (
  settings: WebDavSettings,
  password?: string,
) => invoke<WebDavSettings>("save_webdav_settings", { settings, password });
export const testWebDav = () => invoke("test_webdav_connection");
export const listWebDav = () => invoke<WebDavSnapshot[]>("list_webdav_backups");
export const uploadWebDav = (source: string) =>
  invoke<WebDavSnapshot>("upload_webdav_backup", { source });
export const downloadWebDav = (name: string, destination: string) =>
  invoke("download_webdav_backup", { name, destination });
export const deleteWebDav = (name: string) =>
  invoke("delete_webdav_backup", { name, confirmed: true });
