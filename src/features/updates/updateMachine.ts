export type UpdateSource = "automatic" | "manual";
export type UpdateOperation = "check" | "download" | "prepare" | "install";
export type UpdateRetryTarget = "check" | "download" | "install";

export interface UpdateMetadata {
  version: string;
  currentVersion: string;
  date?: string;
  body: string;
  bodyTruncated: boolean;
  contentLength?: number;
}

export type UpdateState =
  | { status: "idle" }
  | { status: "checking"; source: UpdateSource }
  | { status: "current"; checkedAt: string }
  | { status: "available"; metadata: UpdateMetadata }
  | {
      status: "downloading";
      metadata: UpdateMetadata;
      downloaded: number;
      total?: number;
    }
  | { status: "ready"; metadata: UpdateMetadata }
  | { status: "preparing"; metadata: UpdateMetadata }
  | { status: "installing"; metadata: UpdateMetadata }
  | {
      status: "error";
      operation: UpdateOperation;
      publicCode: string;
      retryTarget: UpdateRetryTarget;
      metadata?: UpdateMetadata;
    };

export type UpdateAction =
  | { type: "checkStarted"; source: UpdateSource }
  | { type: "checkCurrent"; checkedAt: string }
  | { type: "checkAvailable"; metadata: UpdateMetadata }
  | { type: "downloadStarted"; total?: number }
  | { type: "downloadProgress"; chunkLength: number }
  | { type: "downloadFinished" }
  | { type: "prepareStarted" }
  | { type: "installStarted" }
  | {
      type: "failed";
      operation: UpdateOperation;
      publicCode: string;
      retryTarget: UpdateRetryTarget;
    }
  | { type: "reset" };

export const initialUpdateState: UpdateState = { status: "idle" };

export function canStartUpdateCheck(state: UpdateState): boolean {
  return ["idle", "current", "available", "error"].includes(state.status);
}

function positiveLength(value: number | undefined): number | undefined {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0
    ? value
    : undefined;
}

function addDownloaded(current: number, chunkLength: number): number {
  if (!Number.isFinite(chunkLength) || chunkLength <= 0) return current;
  return Math.min(Number.MAX_SAFE_INTEGER, current + Math.floor(chunkLength));
}

// 非法或过期事件保持原状态，确保并发回调不能跳过下载完成与安装确认边界。
export function updateReducer(
  state: UpdateState,
  action: UpdateAction,
): UpdateState {
  switch (action.type) {
    case "checkStarted":
      return canStartUpdateCheck(state)
        ? { status: "checking", source: action.source }
        : state;
    case "checkCurrent":
      return state.status === "checking"
        ? { status: "current", checkedAt: action.checkedAt }
        : state;
    case "checkAvailable":
      return state.status === "checking"
        ? { status: "available", metadata: action.metadata }
        : state;
    case "downloadStarted": {
      const metadata =
        state.status === "available"
          ? state.metadata
          : state.status === "error" && state.retryTarget === "download"
            ? state.metadata
            : undefined;
      return metadata
        ? {
            status: "downloading",
            metadata,
            downloaded: 0,
            total: positiveLength(action.total),
          }
        : state;
    }
    case "downloadProgress":
      return state.status === "downloading"
        ? {
            ...state,
            downloaded: addDownloaded(state.downloaded, action.chunkLength),
          }
        : state;
    case "downloadFinished":
      return state.status === "downloading"
        ? { status: "ready", metadata: state.metadata }
        : state;
    case "prepareStarted": {
      const metadata =
        state.status === "ready"
          ? state.metadata
          : state.status === "error" && state.retryTarget === "install"
            ? state.metadata
            : undefined;
      return metadata ? { status: "preparing", metadata } : state;
    }
    case "installStarted":
      return state.status === "preparing"
        ? { status: "installing", metadata: state.metadata }
        : state;
    case "failed": {
      const metadata = "metadata" in state ? state.metadata : undefined;
      return {
        status: "error",
        operation: action.operation,
        publicCode: action.publicCode,
        retryTarget: action.retryTarget,
        metadata,
      };
    }
    case "reset":
      return initialUpdateState;
  }
}
