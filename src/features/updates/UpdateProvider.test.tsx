// @vitest-environment jsdom

import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { StrictMode, type PropsWithChildren } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  resetAutomaticUpdateCheckForTests,
  UpdateProvider,
  useUpdates,
} from "./UpdateProvider";
import type { UpdateService } from "./updateService";

function service(overrides: Partial<UpdateService> = {}): UpdateService {
  return {
    check: vi.fn().mockResolvedValue(null),
    download: vi.fn(),
    install: vi.fn(),
    dispose: vi.fn(),
    ...overrides,
  };
}

beforeEach(() => resetAutomaticUpdateCheckForTests());
afterEach(cleanup);

describe("UpdateProvider", () => {
  it("checks automatically once under StrictMode", async () => {
    const updater = service();
    const wrapper = ({ children }: PropsWithChildren) => (
      <StrictMode>
        <UpdateProvider service={updater}>{children}</UpdateProvider>
      </StrictMode>
    );
    const { result } = renderHook(() => useUpdates(), { wrapper });

    await waitFor(() => expect(result.current.state.status).toBe("current"));
    expect(updater.check).toHaveBeenCalledOnce();
  });

  it("keeps download and install as separate actions", async () => {
    const updater = service({
      check: vi.fn().mockResolvedValue({
        version: "0.1.0-2",
        currentVersion: "0.1.0-1",
        body: "",
        bodyTruncated: false,
      }),
      download: vi.fn(async (onEvent) => {
        onEvent({ event: "Started", data: { contentLength: 12 } });
        onEvent({ event: "Progress", data: { chunkLength: 12 } });
        onEvent({ event: "Finished" });
      }),
      install: vi.fn(async (onPrepared) => onPrepared?.()),
    });
    const wrapper = ({ children }: PropsWithChildren) => (
      <UpdateProvider service={updater} automaticCheck={false}>
        {children}
      </UpdateProvider>
    );
    const { result } = renderHook(() => useUpdates(), { wrapper });

    await act(() => result.current.checkForUpdates());
    expect(result.current.state.status).toBe("available");
    expect(updater.install).not.toHaveBeenCalled();

    await act(() => result.current.downloadUpdate());
    expect(result.current.state.status).toBe("ready");
    expect(updater.install).not.toHaveBeenCalled();

    await act(() => result.current.installUpdate());
    expect(updater.install).toHaveBeenCalledOnce();
    expect(result.current.state.status).toBe("installing");
  });
});
