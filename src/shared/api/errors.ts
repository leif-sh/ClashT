export interface CommandError {
  code: string;
  message: string;
  detail?: string;
}

export function normalizeCommandError(error: unknown): CommandError {
  if (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    "message" in error &&
    typeof error.code === "string" &&
    typeof error.message === "string"
  ) {
    return error as CommandError;
  }

  return {
    code: "unknown",
    message: error instanceof Error ? error.message : String(error),
  };
}
