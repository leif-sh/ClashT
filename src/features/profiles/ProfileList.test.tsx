// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import i18n from "../../shared/i18n";
import type { Profile } from "../../shared/api/profiles";
import { ProfileForm } from "./ProfileForm";
import { ProfileList } from "./ProfileList";

const profile: Profile = {
  id: "e4ae2254-62dd-4887-91af-f3a3a96e57f6",
  name: "Work",
  source_kind: "subscription",
  status: "ready",
  created_at: "2026-06-14T00:00:00Z",
  updated_at: "2026-06-14T00:00:00Z",
  last_success_at: "2026-06-14T00:00:00Z",
  masked_source_url: "https://example.com/…",
  subscription_user_agent: "mihomo",
  update_interval_minutes: 60,
  suggested_update_interval_minutes: null,
  next_update_at: null,
  consecutive_failures: 0,
  last_error: null,
  last_error_detail: null,
  update_paused_reason: null,
  subscription_usage: {
    upload: 0,
    download: 1024,
    total: 2048,
    expires_at: null,
  },
  config_version: 1,
  config_hash: "hash",
  is_active: false,
  composite_member_count: 0,
  referenced_by_count: 0,
};

const handlers = {
  onRename: vi.fn(),
  onUpdate: vi.fn(),
  onRefresh: vi.fn(),
  onRefreshComposite: vi.fn(),
  onSwitch: vi.fn(),
  onDelete: vi.fn(),
};

afterEach(cleanup);
beforeAll(() => i18n.changeLanguage("zh-CN"));
beforeEach(() => {
  vi.clearAllMocks();
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function close() {
    this.removeAttribute("open");
    this.dispatchEvent(new Event("close"));
  };
});

describe("ProfileList", () => {
  it("subtracts upload and download from total and preserves local expiry time", () => {
    const expiresAt = "2026-10-14T23:30:00Z";
    render(
      <ProfileList
        profiles={[
          {
            ...profile,
            subscription_usage: {
              upload: 1024 * 1024,
              download: 2 * 1024 * 1024,
              total: 10 * 1024 * 1024,
              expires_at: expiresAt,
            },
          },
        ]}
        progress={{}}
        {...handlers}
      />,
    );
    expect(screen.getByText("剩余流量").nextElementSibling).toHaveTextContent(
      "7 MiB",
    );
    expect(
      screen.getByText(
        new Intl.DateTimeFormat("zh-CN", {
          dateStyle: "medium",
          timeStyle: "medium",
        }).format(new Date(expiresAt)),
      ),
    ).toBeInTheDocument();
  });

  it.each([null, "1970-01-01T00:00:00Z", "invalid"])(
    "does not invent usage or an expiry for missing metadata (%s)",
    (expiresAt) => {
      render(
        <ProfileList
          profiles={[
            {
              ...profile,
              subscription_usage: {
                upload: null,
                download: 1024,
                total: null,
                expires_at: expiresAt,
              },
            },
          ]}
          progress={{}}
          {...handlers}
        />,
      );
      expect(screen.getByText("剩余流量").nextElementSibling).toHaveTextContent(
        "—",
      );
      expect(screen.queryByText("到期时间")).not.toBeInTheDocument();
    },
  );

  it.each([
    ["20g", "9月1日", "9月1日"],
    ["100g", "unlimited", "不限时"],
    ["100g", null, null],
  ])(
    "uses node metadata without inventing an expiry (%s, %s)",
    (remaining, expiry, display) => {
      render(
        <ProfileList
          profiles={[
            {
              ...profile,
              subscription_usage: {
                upload: null,
                download: null,
                total: null,
                expires_at: null,
                remaining_label: remaining,
                expires_label: expiry,
              },
            },
          ]}
          progress={{}}
          {...handlers}
        />,
      );
      expect(screen.getByText("剩余流量").nextElementSibling).toHaveTextContent(
        remaining,
      );
      if (display)
        expect(
          screen.getByText("到期时间").nextElementSibling,
        ).toHaveTextContent(display);
      else expect(screen.queryByText("到期时间")).not.toBeInTheDocument();
    },
  );

  it("uses header data ahead of node labels and clamps exhausted traffic to zero", () => {
    render(
      <ProfileList
        profiles={[
          {
            ...profile,
            subscription_usage: {
              upload: 1024,
              download: 2048,
              total: 2048,
              expires_at: null,
              remaining_label: "100g",
            },
          },
        ]}
        progress={{}}
        {...handlers}
      />,
    );
    expect(screen.getByText("剩余流量").nextElementSibling).toHaveTextContent(
      "0 B",
    );
    expect(screen.queryByText("100g")).not.toBeInTheDocument();
  });

  it("shows an accessible empty state", () => {
    render(<ProfileList profiles={[]} progress={{}} {...handlers} />);
    expect(screen.getByText(/还没有 Profile/)).toBeInTheDocument();
  });

  it("renders only masked subscription details", () => {
    render(<ProfileList profiles={[profile]} progress={{}} {...handlers} />);
    expect(screen.getByRole("heading", { name: "Work" })).toBeInTheDocument();
    expect(screen.getByText("https://example.com/…")).toBeInTheDocument();
    expect(screen.getByText("mihomo")).toBeInTheDocument();
    expect(screen.queryByText(/token=/)).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "编辑" })).toBeEnabled();
  });

  it("renders the same controls in English", async () => {
    await i18n.changeLanguage("en");
    render(<ProfileList profiles={[profile]} progress={{}} {...handlers} />);
    expect(screen.getByRole("button", { name: "Edit" })).toBeEnabled();
    expect(
      screen.getByRole("button", { name: "Switch to this profile" }),
    ).toBeEnabled();
    await i18n.changeLanguage("zh-CN");
  });

  it("explains when a slow configuration check is retried", () => {
    render(
      <ProfileList
        profiles={[profile]}
        progress={{
          [profile.id]: {
            profile_id: profile.id,
            stage: "retrying_validation",
            percent: 70,
          },
        }}
        {...handlers}
      />,
    );

    expect(screen.getByRole("status")).toHaveTextContent(
      "首次检查较慢，正在自动重试",
    );
    expect(screen.getByRole("button", { name: "更新并校验" })).toBeDisabled();
  });

  it("requires explicit confirmation before deleting a profile", () => {
    const onDelete = vi.fn();
    render(
      <ProfileList
        profiles={[profile]}
        progress={{}}
        {...handlers}
        onDelete={onDelete}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "删除" }));
    expect(
      screen.getByRole("heading", { name: "删除 Profile？" }),
    ).toBeInTheDocument();
    expect(screen.getByText(/确定删除“Work”/)).toBeInTheDocument();
    expect(onDelete).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "取消" }));
    expect(onDelete).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "删除" }));
    fireEvent.click(screen.getByRole("button", { name: "确认删除" }));
    expect(onDelete).toHaveBeenCalledOnce();
    expect(onDelete).toHaveBeenCalledWith(profile.id);
  });

  it("does not expose User-Agent editing and preserves the saved value", async () => {
    const onUpdate = vi.fn().mockResolvedValue(profile);
    render(
      <ProfileList
        profiles={[profile]}
        progress={{}}
        {...handlers}
        onUpdate={onUpdate}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "编辑" }));
    expect(screen.queryByLabelText(/订阅 User-Agent/)).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText(/更新间隔/), {
      target: { value: "120" },
    });
    fireEvent.click(screen.getByRole("button", { name: "保存" }));

    expect(onUpdate).toHaveBeenCalledWith(profile.id, "", 120, "mihomo");
  });

  it("shows a sanitized mihomo diagnostic beside the localized error", () => {
    render(
      <ProfileList
        profiles={[
          {
            ...profile,
            status: "failed",
            last_error: "core_config_test_failed",
            last_error_detail: "proxy 0 has invalid cipher",
          },
        ]}
        progress={{}}
        {...handlers}
      />,
    );

    expect(screen.getByRole("alert")).toHaveTextContent(
      "proxy 0 has invalid cipher",
    );
  });
});

describe("ProfileForm", () => {
  it("prevents duplicate submissions while a profile operation is running", () => {
    render(<ProfileForm busy onCreate={vi.fn()} onImport={vi.fn()} />);

    expect(screen.getByRole("button", { name: "添加订阅" })).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "导入本地 YAML" }),
    ).toBeDisabled();
  });

  it("uses the internal User-Agent without exposing its configuration", () => {
    const onCreate = vi.fn();
    render(<ProfileForm busy={false} onCreate={onCreate} onImport={vi.fn()} />);

    expect(screen.queryByLabelText(/订阅 User-Agent/)).not.toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("名称"), {
      target: { value: "Work" },
    });
    fireEvent.change(screen.getByLabelText("订阅地址"), {
      target: { value: "https://example.com/subscription" },
    });
    fireEvent.click(screen.getByRole("button", { name: "添加订阅" }));

    expect(onCreate).toHaveBeenCalledWith(
      "Work",
      "https://example.com/subscription",
      1440,
      "mihomo",
    );
  });
});
