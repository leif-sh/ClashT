// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "../../shared/i18n";
import { ProxiesPage } from "./ProxiesPage";

const useProxyCatalogMock = vi.hoisted(() => vi.fn());

vi.mock("../../features/proxies/useProxyCatalog", () => ({
  useProxyCatalog: useProxyCatalogMock,
}));

function emptyProxyCatalog() {
  return {
    catalog: null,
    loading: false,
    errorCode: null,
    operation: null,
    activeJob: null,
    delayResults: {},
    refresh: vi.fn(),
    select: vi.fn(),
    testOne: vi.fn(),
    startBatch: vi.fn(),
    cancelBatch: vi.fn(),
  };
}

function nodeNames(container: HTMLElement) {
  return [...container.querySelectorAll(".node-identity strong")].map(
    (node) => node.textContent,
  );
}

vi.mock("../../features/network/NetworkQuickControls", () => ({
  NetworkQuickControls: ({
    onOpenChain,
    onOpenSpeed,
  }: {
    onOpenChain: () => void;
    onOpenSpeed: () => void;
  }) => (
    <section aria-label="Runtime policy">
      <button onClick={onOpenChain}>Proxy chain</button>
      <button onClick={onOpenSpeed}>Exit speed</button>
    </section>
  ),
}));

vi.mock("../../features/proxies/ChainAndSpeedPanel", () => ({
  ChainAndSpeedPanel: ({
    onBack,
    view,
  }: {
    onBack: () => void;
    view: "chain" | "speed";
  }) => (
    <section aria-label={`${view} tool`}>
      <button onClick={onBack}>Back to node catalog</button>
    </section>
  ),
}));

afterEach(cleanup);
beforeEach(() => {
  window.localStorage.clear();
  useProxyCatalogMock.mockReturnValue(emptyProxyCatalog());
});

describe("ProxiesPage", () => {
  it("keeps tools secondary to the runtime policy and node catalog", () => {
    render(<ProxiesPage />);

    expect(screen.getByLabelText("Runtime policy")).toBeVisible();
    expect(screen.getByText("Node catalog")).toBeVisible();
    expect(screen.queryByLabelText("chain tool")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Refresh" }),
    ).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Proxy chain" }));
    expect(screen.getByLabelText("chain tool")).toBeVisible();
    expect(screen.queryByText("Node catalog")).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "Back to node catalog" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Exit speed" }));
    expect(screen.getByLabelText("speed tool")).toBeVisible();
  });

  it("keeps the current node first through availability filtering and sorting", () => {
    useProxyCatalogMock.mockReturnValue({
      ...emptyProxyCatalog(),
      catalog: {
        profile_id: "profile-1",
        source: "controller",
        core_running: true,
        fetched_at: "2026-08-17T00:00:00Z",
        groups: [
          {
            name: "GLOBAL",
            kind: "select",
            current: "[A] Zulu",
            selectable: true,
            nodes: [
              {
                name: "[A] Zulu",
                proxy_type: "ss",
                delay_ms: 900,
                availability: "failed",
              },
              {
                name: "[A] Alpha",
                proxy_type: "ss",
                delay_ms: 100,
                availability: "available",
              },
              {
                name: "[B] Beta",
                proxy_type: "ss",
                delay_ms: 50,
                availability: "available",
              },
            ],
          },
        ],
      },
    });

    const { container } = render(<ProxiesPage />);
    expect(nodeNames(container)).toEqual(["[A] Zulu", "[A] Alpha", "[B] Beta"]);

    fireEvent.change(screen.getByLabelText("Sort"), {
      target: { value: "delay" },
    });
    expect(nodeNames(container)).toEqual(["[A] Zulu", "[B] Beta", "[A] Alpha"]);

    fireEvent.change(screen.getByLabelText("Availability"), {
      target: { value: "available" },
    });
    expect(nodeNames(container)).toEqual(["[A] Zulu", "[B] Beta", "[A] Alpha"]);

    fireEvent.change(screen.getByLabelText("Search nodes"), {
      target: { value: "Alpha" },
    });
    expect(nodeNames(container)).toEqual(["[A] Alpha"]);

    fireEvent.change(screen.getByLabelText("Search nodes"), {
      target: { value: "" },
    });
    fireEvent.change(screen.getByLabelText("Source"), {
      target: { value: "B" },
    });
    expect(nodeNames(container)).toEqual(["[B] Beta"]);
  });

  it("opens the current group then restores the last browsed group", () => {
    useProxyCatalogMock.mockReturnValue({
      ...emptyProxyCatalog(),
      catalog: {
        profile_id: "profile-1",
        source: "controller",
        core_running: true,
        fetched_at: "2026-08-17T00:00:00Z",
        groups: [
          {
            name: "Fallback",
            kind: "select",
            current: "Fallback Node",
            selectable: true,
            nodes: [
              {
                name: "Fallback Node",
                proxy_type: "ss",
                delay_ms: 20,
                availability: "available",
              },
            ],
          },
          {
            name: "Selected Group",
            kind: "select",
            current: "Selected Node",
            selectable: true,
            nodes: [
              {
                name: "Selected Node",
                proxy_type: "ss",
                delay_ms: 10,
                availability: "available",
              },
            ],
          },
          {
            name: "GLOBAL",
            kind: "global",
            current: "Selected Group",
            selectable: true,
            nodes: [],
          },
        ],
      },
    });

    const { container, unmount } = render(<ProxiesPage />);

    expect(
      screen.getByRole("button", { name: /Selected Group/ }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(nodeNames(container)).toEqual(["Selected Node"]);

    fireEvent.click(
      within(screen.getByLabelText("Proxy groups")).getByRole("button", {
        name: /Fallback/,
      }),
    );
    expect(nodeNames(container)).toEqual(["Fallback Node"]);
    unmount();

    const remounted = render(<ProxiesPage />);
    expect(
      within(screen.getByLabelText("Proxy groups")).getByRole("button", {
        name: /Fallback/,
      }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(nodeNames(remounted.container)).toEqual(["Fallback Node"]);
  });

  it("keeps the existing order when the group has no current node", () => {
    useProxyCatalogMock.mockReturnValue({
      ...emptyProxyCatalog(),
      catalog: {
        profile_id: "profile-1",
        source: "controller",
        core_running: true,
        fetched_at: "2026-08-17T00:00:00Z",
        groups: [
          {
            name: "GLOBAL",
            kind: "select",
            current: null,
            selectable: true,
            nodes: [
              {
                name: "Zulu",
                proxy_type: "ss",
                delay_ms: 10,
                availability: "available",
              },
              {
                name: "Alpha",
                proxy_type: "ss",
                delay_ms: 20,
                availability: "available",
              },
            ],
          },
        ],
      },
    });

    const { container } = render(<ProxiesPage />);
    expect(nodeNames(container)).toEqual(["Alpha", "Zulu"]);
  });
});
