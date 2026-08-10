// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../shared/i18n";
import type { Profile } from "../../shared/api/profiles";
import { CompositeProfileDialog } from "./CompositeProfileDialog";

const profile = (id: string, name: string): Profile => ({
  id,
  name,
  source_kind: "local",
  status: "ready",
  created_at: "2026-08-10T00:00:00Z",
  updated_at: "2026-08-10T00:00:00Z",
  last_success_at: "2026-08-10T00:00:00Z",
  masked_source_url: null,
  subscription_user_agent: null,
  update_interval_minutes: null,
  suggested_update_interval_minutes: null,
  next_update_at: null,
  consecutive_failures: 0,
  last_error: null,
  last_error_detail: null,
  update_paused_reason: null,
  subscription_usage: {
    upload: null,
    download: null,
    total: null,
    expires_at: null,
  },
  config_version: 1,
  config_hash: `hash-${id}`,
  is_active: false,
  composite_member_count: 0,
  referenced_by_count: 0,
});

afterEach(cleanup);
beforeAll(() => i18n.changeLanguage("zh-CN"));
beforeEach(() => {
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function close() {
    this.removeAttribute("open");
    this.dispatchEvent(new Event("close"));
  };
});

it("requires explicit members and previews the generated result", async () => {
  const onPreview = vi.fn().mockResolvedValue({
    node_count: 3,
    provider_count: 1,
    enabled_member_count: 2,
    warnings: [],
    generated_names: ["[工作] A"],
    group_names: ["GLOBAL"],
  });
  render(
    <CompositeProfileDialog
      profiles={[profile("one", "工作"), profile("two", "备用")]}
      busy={false}
      onPreview={onPreview}
      onCreate={vi.fn()}
      onUpdate={vi.fn()}
      onGetHealth={vi.fn()}
    />,
  );

  fireEvent.click(screen.getByRole("button", { name: "新建组合" }));
  fireEvent.change(screen.getByLabelText("名称"), {
    target: { value: "组合" },
  });
  fireEvent.click(screen.getByRole("checkbox", { name: /工作/ }));
  fireEvent.click(screen.getByRole("checkbox", { name: /备用/ }));
  fireEvent.click(screen.getByRole("button", { name: "预览结果" }));

  expect(onPreview).toHaveBeenCalledWith(
    "组合",
    expect.arrayContaining([
      expect.objectContaining({ profile_id: "one", alias: "工作" }),
      expect.objectContaining({ profile_id: "two", alias: "备用" }),
    ]),
  );
  expect(
    await screen.findByText("3 个节点 · 1 个 Provider"),
  ).toBeInTheDocument();
});
