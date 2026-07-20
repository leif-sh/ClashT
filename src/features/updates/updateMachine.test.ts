import { describe, expect, it } from "vitest";
import {
  initialUpdateState,
  updateReducer,
  type UpdateMetadata,
} from "./updateMachine";

const metadata: UpdateMetadata = {
  version: "0.1.0-2",
  currentVersion: "0.1.0-1",
  body: "changes",
  bodyTruncated: false,
};

describe("updateReducer", () => {
  it("requires download completion before preparing an install", () => {
    const available = updateReducer(
      updateReducer(initialUpdateState, {
        type: "checkStarted",
        source: "manual",
      }),
      { type: "checkAvailable", metadata },
    );
    const downloading = updateReducer(available, {
      type: "downloadStarted",
      total: 100,
    });

    expect(updateReducer(downloading, { type: "prepareStarted" })).toBe(
      downloading,
    );
    expect(
      updateReducer(updateReducer(downloading, { type: "downloadFinished" }), {
        type: "prepareStarted",
      }).status,
    ).toBe("preparing");
  });

  it("saturates progress and ignores invalid chunks and totals", () => {
    const available = { status: "available", metadata } as const;
    const downloading = updateReducer(available, {
      type: "downloadStarted",
      total: 0,
    });
    const progressed = updateReducer(downloading, {
      type: "downloadProgress",
      chunkLength: Number.MAX_SAFE_INTEGER,
    });
    const saturated = updateReducer(progressed, {
      type: "downloadProgress",
      chunkLength: 50,
    });

    expect(downloading).toMatchObject({ total: undefined, downloaded: 0 });
    expect(saturated).toMatchObject({ downloaded: Number.MAX_SAFE_INTEGER });
    expect(
      updateReducer(saturated, {
        type: "downloadProgress",
        chunkLength: Number.NaN,
      }),
    ).toEqual(saturated);
  });

  it("rejects overlapping checks", () => {
    const checking = updateReducer(initialUpdateState, {
      type: "checkStarted",
      source: "automatic",
    });
    expect(
      updateReducer(checking, { type: "checkStarted", source: "manual" }),
    ).toBe(checking);
  });
});
