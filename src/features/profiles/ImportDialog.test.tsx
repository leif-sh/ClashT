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
import { ImportDialog } from "./ImportDialog";

const api = vi.hoisted(() => ({
  previewImportText: vi.fn(),
  commitImport: vi.fn(),
  discardImportPreview: vi.fn(),
  getImportPreview: vi.fn(),
  previewImportFile: vi.fn(),
  chooseImportFile: vi.fn(),
  getUrlSchemeStatus: vi.fn(),
  setClashSchemeOwnership: vi.fn(),
}));

vi.mock("../../shared/api/profiles", () => ({
  ...api,
  onImportPreviewReady: vi.fn().mockResolvedValue(() => undefined),
  onImportPreviewFailed: vi.fn().mockResolvedValue(() => undefined),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    onDragDropEvent: vi.fn().mockResolvedValue(() => undefined),
  }),
}));

beforeAll(() => i18n.changeLanguage("zh-CN"));
beforeEach(() => {
  HTMLDialogElement.prototype.showModal = function showModal() {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function close() {
    this.removeAttribute("open");
  };
  api.previewImportText.mockResolvedValue({
    preview_id: "preview-1",
    expires_at: "2026-08-11T01:05:00Z",
    source_kind: "subscription_url",
    suggested_name: "Imported nodes",
    protocol_counts: [{ protocol: "vless", count: 2 }],
    node_count: 2,
    duplicate: { profile_id: "existing", profile_name: "工作" },
    warnings: [],
  });
  api.commitImport.mockResolvedValue({ id: "created" });
  api.getUrlSchemeStatus.mockResolvedValue({
    clasht_owned: true,
    clash_owner: "unregistered",
  });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

it("clears raw input after preview and requires duplicate confirmation before saving", async () => {
  const onImported = vi.fn().mockResolvedValue(undefined);
  render(<ImportDialog busy={false} onImported={onImported} />);

  fireEvent.click(screen.getByRole("button", { name: "打开导入器" }));
  const input = screen.getByLabelText("HTTPS / HTTP 订阅地址");
  fireEvent.change(input, { target: { value: "https://secret.example/sub" } });
  fireEvent.click(screen.getByRole("button", { name: "校验并预览" }));

  expect(
    await screen.findByText("2 个可导入节点 / Provider"),
  ).toBeInTheDocument();
  expect(
    screen.queryByLabelText("HTTPS / HTTP 订阅地址"),
  ).not.toBeInTheDocument();
  const save = screen.getByRole("button", { name: "确认保存" });
  expect(save).toBeDisabled();
  fireEvent.click(screen.getByRole("checkbox"));
  expect(save).toBeEnabled();
  fireEvent.click(save);

  await waitFor(() =>
    expect(api.commitImport).toHaveBeenCalledWith({
      preview_id: "preview-1",
      name: "Imported nodes",
      confirmed: true,
      allow_duplicate: true,
    }),
  );
  expect(onImported).toHaveBeenCalled();
});
