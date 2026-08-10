import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";

export type ProfileSourceKind = "subscription" | "local" | "composite";
export type ProfileStatus =
  | "pending"
  | "ready"
  | "degraded"
  | "updating"
  | "invalid"
  | "failed"
  | "disabled";

export interface SubscriptionUsage {
  upload: number | null;
  download: number | null;
  total: number | null;
  expires_at: string | null;
}

export interface Profile {
  id: string;
  name: string;
  source_kind: ProfileSourceKind;
  status: ProfileStatus;
  created_at: string;
  updated_at: string;
  last_success_at: string | null;
  masked_source_url: string | null;
  subscription_user_agent: string | null;
  update_interval_minutes: number | null;
  suggested_update_interval_minutes: number | null;
  next_update_at: string | null;
  consecutive_failures: number;
  last_error: string | null;
  last_error_detail: string | null;
  update_paused_reason: string | null;
  subscription_usage: SubscriptionUsage;
  config_version: number;
  config_hash: string | null;
  is_active: boolean;
  composite_member_count: number;
  referenced_by_count: number;
}

export interface CompositeMemberInput {
  profile_id: string;
  alias: string;
  enabled: boolean;
  order: number;
}

export interface CompositePreview {
  node_count: number;
  provider_count: number;
  enabled_member_count: number;
  warnings: Array<{ code: string; member_id: string }>;
  generated_names: string[];
  group_names: string[];
}

export interface CompositeProfileResult {
  profile: Profile;
  preview: CompositePreview;
}

export interface CompositeHealth {
  profile_id: string;
  revision: number;
  status: ProfileStatus;
  members: Array<{
    profile_id: string;
    alias: string;
    enabled: boolean;
    order: number;
    status: ProfileStatus;
    last_success_at: string | null;
    last_error: string | null;
  }>;
}

export interface ProfileProgress {
  profile_id: string;
  stage:
    | "importing"
    | "downloading"
    | "validating"
    | "retrying_validation"
    | "saved"
    | "switched";
  percent: number;
}

export interface ActiveProfileChanged {
  profile_id: string;
  config_version: number;
}

export interface ProfileOperationFailed {
  profile_id: string | null;
  code: string;
  message: string;
  detail?: string;
}

export function listProfiles(): Promise<Profile[]> {
  return invoke<Profile[]>("list_profiles");
}

export function createSubscription(input: {
  name: string;
  source_url: string;
  user_agent: string;
  update_interval_minutes: number;
}): Promise<Profile> {
  return invoke<Profile>("create_subscription", { input });
}

export function updateSubscription(input: {
  id: string;
  source_url?: string;
  user_agent: string;
  update_interval_minutes: number;
}): Promise<Profile> {
  return invoke<Profile>("update_subscription", { input });
}

export function renameProfile(id: string, name: string): Promise<Profile> {
  return invoke<Profile>("rename_profile", { input: { id, name } });
}

export function deleteProfile(id: string): Promise<void> {
  return invoke("delete_profile", { id });
}

export function refreshProfile(id: string): Promise<Profile> {
  return invoke<Profile>("refresh_profile", { id });
}

export function switchProfile(id: string): Promise<Profile> {
  return invoke<Profile>("switch_profile", { id });
}

export function previewCompositeProfile(input: {
  name: string;
  members: CompositeMemberInput[];
}): Promise<CompositePreview> {
  return invoke<CompositePreview>("preview_composite_profile", { input });
}

export function createCompositeProfile(input: {
  name: string;
  members: CompositeMemberInput[];
}): Promise<CompositeProfileResult> {
  return invoke<CompositeProfileResult>("create_composite_profile", { input });
}

export function updateCompositeProfile(input: {
  id: string;
  members: CompositeMemberInput[];
}): Promise<CompositeProfileResult> {
  return invoke<CompositeProfileResult>("update_composite_profile", { input });
}

export function refreshCompositeProfile(
  id: string,
): Promise<CompositeProfileResult> {
  return invoke<CompositeProfileResult>("refresh_composite_profile", { id });
}

export function getCompositeHealth(id: string): Promise<CompositeHealth> {
  return invoke<CompositeHealth>("get_composite_health", { id });
}

export async function importLocalProfile(
  name: string,
): Promise<Profile | null> {
  const path = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "YAML", extensions: ["yaml", "yml"] }],
  });
  if (path === null) return null;
  return invoke<Profile>("import_local_profile", {
    input: { name, path },
  });
}

export function onProfileListChanged(handler: () => void): Promise<UnlistenFn> {
  return listen("profile://list-changed", handler);
}

export function onProfileProgress(
  handler: (progress: ProfileProgress) => void,
): Promise<UnlistenFn> {
  return listen<ProfileProgress>("profile://update-progress", (event) => {
    handler(event.payload);
  });
}

export function onProfileOperationFailed(
  handler: (failure: ProfileOperationFailed) => void,
): Promise<UnlistenFn> {
  return listen<ProfileOperationFailed>("profile://operation-failed", (event) =>
    handler(event.payload),
  );
}

export function onActiveProfileChanged(
  handler: (event: ActiveProfileChanged) => void,
): Promise<UnlistenFn> {
  return listen<ActiveProfileChanged>("profile://active-changed", (event) => {
    handler(event.payload);
  });
}
