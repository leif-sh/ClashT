// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  getAutostartStatus,
  setAutostartEnabled,
} from "../../shared/api/autostart";
import i18n from "../../shared/i18n";
import { AutostartSetting } from "./AutostartSetting";

vi.mock("../../shared/api/autostart", () => ({
  getAutostartStatus: vi.fn(),
  setAutostartEnabled: vi.fn(),
}));

const getStatusMock = vi.mocked(getAutostartStatus);
const setEnabledMock = vi.mocked(setAutostartEnabled);

beforeEach(async () => {
  vi.clearAllMocks();
  await i18n.changeLanguage("en");
});

afterEach(cleanup);

describe("AutostartSetting", () => {
  it("loads the system state and updates it after verification", async () => {
    getStatusMock.mockResolvedValue({ enabled: false });
    setEnabledMock.mockResolvedValue({ enabled: true });
    render(<AutostartSetting />);

    const control = screen.getByRole("switch", {
      name: "Start clashT when Windows starts",
    });
    expect(control).toBeDisabled();
    await waitFor(() => expect(control).toBeEnabled());
    expect(control).not.toBeChecked();

    fireEvent.click(control);
    expect(control).toBeDisabled();
    await waitFor(() => expect(control).toBeChecked());
    expect(setEnabledMock).toHaveBeenCalledWith(true);
  });

  it("keeps the last verified state when an update fails", async () => {
    getStatusMock.mockResolvedValue({ enabled: true });
    setEnabledMock.mockRejectedValue({
      code: "autostart_update_failed",
      message: "failed",
    });
    render(<AutostartSetting />);

    const control = screen.getByRole("switch", {
      name: "Start clashT when Windows starts",
    });
    await waitFor(() => expect(control).toBeEnabled());
    expect(control).toBeChecked();

    fireEvent.click(control);

    expect(
      await screen.findByText("Windows startup setting could not be changed."),
    ).toBeInTheDocument();
    expect(control).toBeChecked();
  });

  it("reports an unavailable system state and keeps an unknown switch disabled", async () => {
    getStatusMock.mockRejectedValue({
      code: "autostart_unavailable",
      message: "failed",
    });
    render(<AutostartSetting />);

    expect(
      await screen.findByText("Windows startup status is unavailable."),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("switch", {
        name: "Start clashT when Windows starts",
      }),
    ).toBeDisabled();
  });
});
