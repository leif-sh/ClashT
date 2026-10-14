import { describe, expect, it, vi } from "vitest";
import { createRefreshQueue } from "./refreshQueue";

describe("refresh queue", () => {
  it("coalesces an event burst and rejects the snapshot preceding the event", async () => {
    let complete!: (value: number) => void;
    const read = vi
      .fn()
      .mockImplementationOnce(
        () =>
          new Promise<number>((resolve) => {
            complete = resolve;
          }),
      )
      .mockResolvedValue(2);
    const apply = vi.fn();
    const settled = vi.fn();
    const queue = createRefreshQueue(read, apply, vi.fn(), settled);
    queue.activate();
    const first = queue.refresh();
    queue.invalidate();
    for (let i = 0; i < 20; i++) expect(queue.refresh()).toBe(first);
    expect(read).toHaveBeenCalledOnce();
    complete(1);
    await first;
    expect(read).toHaveBeenCalledTimes(2);
    expect(apply.mock.calls).toEqual([[2]]);
    expect(settled).toHaveBeenCalledOnce();
  });

  it("ignores unmounted responses, reports failure, and permits retry", async () => {
    let complete!: (value: number) => void;
    const read = vi
      .fn()
      .mockImplementationOnce(
        () =>
          new Promise<number>((resolve) => {
            complete = resolve;
          }),
      )
      .mockRejectedValueOnce(new Error("failed"))
      .mockResolvedValue(3);
    const apply = vi.fn();
    const fail = vi.fn();
    const queue = createRefreshQueue(read, apply, fail, vi.fn());
    queue.activate();
    const pending = queue.refresh();
    queue.cancel();
    complete(1);
    await pending;
    expect(apply).not.toHaveBeenCalled();
    queue.activate();
    await queue.refresh();
    expect(fail).toHaveBeenCalledOnce();
    await queue.refresh();
    expect(apply).toHaveBeenCalledWith(3);
  });
});
