// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../shared/i18n";
import {
  defaultAppSettings,
  defaultSubscriptionUserAgents,
} from "../../shared/api/settings";
import { SubscriptionUserAgentsPanel } from "./SubscriptionUserAgentsPanel";

const state = vi.hoisted(() => ({
  update: vi.fn(),
  error: null as { code: string; message: string } | null,
}));
vi.mock("../../shared/settings/AppSettingsProvider", () => ({
  useAppSettings: () => ({
    settings: defaultAppSettings,
    loading: false,
    ...state,
  }),
}));
beforeAll(async () => {
  await i18n.changeLanguage("zh-CN");
});
beforeEach(() => {
  state.update.mockReset().mockResolvedValue(true);
  state.error = null;
});
afterEach(cleanup);

it("adds, edits, reorders and removes entries before saving their priority", async () => {
  render(<SubscriptionUserAgentsPanel />);
  expect(screen.getByRole("button", { name: "保存" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "新增 UA" }));
  fireEvent.change(screen.getByLabelText("优先级 6"), {
    target: { value: "custom/1" },
  });
  fireEvent.click(screen.getByRole("button", { name: "上移第 6 项" }));
  expect(screen.getByLabelText("优先级 5")).toHaveValue("custom/1");
  fireEvent.click(screen.getByRole("button", { name: "下移第 5 项" }));
  fireEvent.click(screen.getByRole("button", { name: "删除第 2 项" }));
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
  await waitFor(() =>
    expect(state.update).toHaveBeenCalledWith({
      subscription_user_agents: [
        defaultSubscriptionUserAgents[0],
        ...defaultSubscriptionUserAgents.slice(2),
        "custom/1",
      ],
    }),
  );
  expect(await screen.findByRole("status")).toHaveTextContent("已保存");
});

it("rejects duplicate and invalid entries without persisting", () => {
  render(<SubscriptionUserAgentsPanel />);
  const input = screen.getByLabelText("优先级 2");
  for (const value of [defaultSubscriptionUserAgents[0], "", " leading"]) {
    fireEvent.change(input, { target: { value } });
    fireEvent.click(screen.getByRole("button", { name: "保存" }));
    expect(screen.getByRole("alert")).toHaveTextContent("不重复");
  }
  expect(state.update).not.toHaveBeenCalled();
});

it("preserves a failed draft and can restore defaults", async () => {
  state.update.mockResolvedValue(false);
  state.error = { code: "invalid_settings", message: "save failed" };
  render(<SubscriptionUserAgentsPanel />);
  fireEvent.change(screen.getByLabelText("优先级 1"), {
    target: { value: "custom" },
  });
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "保存" })).toBeEnabled(),
  );
  expect(screen.getByLabelText("优先级 1")).toHaveValue("custom");
  expect(screen.getByRole("alert")).toBeInTheDocument();
  expect(screen.queryByRole("status")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "恢复默认" }));
  expect(screen.getByLabelText("优先级 1")).toHaveValue(
    defaultSubscriptionUserAgents[0],
  );
});

it("disables controls while saving and prevents duplicate requests", async () => {
  let finish!: (success: boolean) => void;
  state.update.mockImplementation(
    () =>
      new Promise<boolean>((resolve) => {
        finish = resolve;
      }),
  );
  render(<SubscriptionUserAgentsPanel />);
  fireEvent.click(screen.getByRole("button", { name: "恢复默认" }));
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
  expect(screen.getByRole("button", { name: "保存中…" })).toBeDisabled();
  expect(screen.getByLabelText("优先级 1")).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "保存中…" }));
  expect(state.update).toHaveBeenCalledOnce();
  finish(true);
  expect(await screen.findByRole("status")).toHaveTextContent("已保存");
});
