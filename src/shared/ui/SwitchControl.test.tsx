// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SwitchControl } from "./SwitchControl";

afterEach(cleanup);

describe("SwitchControl", () => {
  it("exposes switch semantics and requests the next state", () => {
    const onCheckedChange = vi.fn();
    render(
      <SwitchControl
        checked={false}
        label="Start core on launch"
        onCheckedChange={onCheckedChange}
      />,
    );

    const control = screen.getByRole("switch", {
      name: "Start core on launch",
    });
    expect(control).not.toBeChecked();

    fireEvent.click(control);

    expect(onCheckedChange).toHaveBeenCalledWith(true);
  });

  it("does not change while disabled", () => {
    const onCheckedChange = vi.fn();
    render(
      <SwitchControl
        checked
        disabled
        label="Local network access"
        onCheckedChange={onCheckedChange}
      />,
    );

    const control = screen.getByRole("switch", {
      name: "Local network access",
    });
    expect(control).toBeChecked();
    expect(control).toBeDisabled();

    fireEvent.click(control);

    expect(onCheckedChange).not.toHaveBeenCalled();
  });
});
