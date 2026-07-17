import { relaunch } from "@tauri-apps/plugin-process";
import {
  check,
  type DownloadEvent,
  type Update,
} from "@tauri-apps/plugin-updater";
import {
  abortUpdateInstall,
  prepareUpdateInstall,
} from "../../shared/api/update";
import type { UpdateMetadata } from "./updateMachine";

const CHECK_TIMEOUT_MS = 15_000;
const MAX_RELEASE_NOTES_BYTES = 16 * 1024;

interface UpdaterApi {
  check: typeof check;
  relaunch: typeof relaunch;
  prepare: typeof prepareUpdateInstall;
  abort: typeof abortUpdateInstall;
}

const defaultApi: UpdaterApi = {
  check,
  relaunch,
  prepare: prepareUpdateInstall,
  abort: abortUpdateInstall,
};

export interface UpdateService {
  check(): Promise<UpdateMetadata | null>;
  download(onEvent: (event: DownloadEvent) => void): Promise<void>;
  install(onPrepared?: () => void): Promise<void>;
  dispose(): Promise<void>;
}

function truncateReleaseNotes(
  body = "",
): Pick<UpdateMetadata, "body" | "bodyTruncated"> {
  const encoded = new TextEncoder().encode(body);
  if (encoded.byteLength <= MAX_RELEASE_NOTES_BYTES) {
    return { body, bodyTruncated: false };
  }

  let end = MAX_RELEASE_NOTES_BYTES;
  const decoder = new TextDecoder("utf-8", { fatal: true });
  while (end > 0) {
    try {
      return {
        body: decoder.decode(encoded.slice(0, end)),
        bodyTruncated: true,
      };
    } catch {
      end -= 1;
    }
  }
  return { body: "", bodyTruncated: true };
}

export function toUpdateMetadata(update: Update): UpdateMetadata {
  return {
    version: update.version,
    currentVersion: update.currentVersion,
    date: update.date,
    ...truncateReleaseNotes(update.body),
  };
}

// 服务独占插件资源对象；UI 只接收脱敏元数据，检查新版本前会关闭旧资源。
export function createUpdateService(
  api: UpdaterApi = defaultApi,
): UpdateService {
  let activeUpdate: Update | null = null;

  async function closeActiveUpdate() {
    const previous = activeUpdate;
    activeUpdate = null;
    await previous?.close();
  }

  return {
    async check() {
      await closeActiveUpdate();
      activeUpdate = await api.check({ timeout: CHECK_TIMEOUT_MS });
      return activeUpdate ? toUpdateMetadata(activeUpdate) : null;
    },

    async download(onEvent) {
      if (!activeUpdate) throw new Error("update_not_available");
      await activeUpdate.download(onEvent);
    },

    async install(onPrepared) {
      if (!activeUpdate) throw new Error("update_not_downloaded");
      await api.prepare(activeUpdate.version);
      try {
        onPrepared?.();
        await activeUpdate.install();
        await api.relaunch();
      } catch (error) {
        await api.abort();
        throw error;
      }
    },

    dispose: closeActiveUpdate,
  };
}

export function mapUpdateError(error: unknown): string {
  if (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    typeof error.code === "string" &&
    error.code.startsWith("update_")
  ) {
    return error.code;
  }
  const detail = error instanceof Error ? error.message : String(error);
  const normalized = detail.toLowerCase();
  if (normalized.includes("timeout") || normalized.includes("timed out")) {
    return "update_timeout";
  }
  if (normalized.includes("signature") || normalized.includes("public key")) {
    return "update_security_error";
  }
  if (normalized.includes("json") || normalized.includes("manifest")) {
    return "update_manifest_invalid";
  }
  if (
    normalized.includes("network") ||
    normalized.includes("connect") ||
    normalized.includes("dns")
  ) {
    return "update_network_unavailable";
  }
  if (normalized.includes("platform") || normalized.includes("target")) {
    return "update_platform_unsupported";
  }
  return "update_unknown";
}
