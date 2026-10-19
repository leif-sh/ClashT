// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { SettingsSection } from "./SettingsSection";

beforeEach(() => {
  vi.stubGlobal("matchMedia", vi.fn().mockReturnValue({ matches: false }));
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function setupAnimation() {
  const { container, unmount, rerender } = render(
    <SettingsSection title="Core" description="Core operations">
      <input aria-label="Draft" defaultValue="unsaved" />
    </SettingsSection>,
  );
  const section = container.querySelector("details")!;
  const summary = container.querySelector("summary")!;
  const content = container.querySelector<HTMLDivElement>(
    ".settings-section-content",
  )!;
  const animations: {
    cancel: ReturnType<typeof vi.fn>;
    onfinish: (() => void) | null;
  }[] = [];
  const animate = vi.fn<
    (
      frames: Keyframe[],
      options: KeyframeAnimationOptions,
    ) => (typeof animations)[number]
  >(() => {
    const animation = {
      cancel: vi.fn(),
      onfinish: null as (() => void) | null,
    };
    animations.push(animation);
    return animation;
  });
  Object.defineProperty(content, "animate", { value: animate });
  const measure = vi
    .spyOn(content, "getBoundingClientRect")
    .mockReturnValue({ height: 240 } as DOMRect);
  return {
    section,
    summary,
    content,
    animations,
    animate,
    measure,
    unmount,
    rerender,
  };
}

it("starts collapsed and preserves drafts when independently toggled", () => {
  const { container } = render(
    <>
      <SettingsSection title="Subscriptions" description="Download preferences">
        <label>
          User-Agent
          <input defaultValue="clashT" />
        </label>
      </SettingsSection>
      <SettingsSection title="Core" description="Core operations">
        <button>Restart core</button>
      </SettingsSection>
    </>,
  );
  const [subscriptions, core] = container.querySelectorAll("details");
  const [subscriptionsToggle, coreToggle] =
    container.querySelectorAll("summary");
  const input = screen.getByLabelText("User-Agent");
  expect(subscriptions).not.toHaveAttribute("open");
  expect(core).not.toHaveAttribute("open");
  expect(input).not.toBeVisible();

  fireEvent.click(subscriptionsToggle);
  expect(input).toBeVisible();
  fireEvent.change(input, { target: { value: "draft-agent" } });
  fireEvent.click(coreToggle);
  expect(subscriptions).toHaveAttribute("open");
  expect(screen.getByRole("button", { name: "Restart core" })).toBeVisible();

  fireEvent.click(subscriptionsToggle);
  expect(input).not.toBeVisible();
  expect(core).toHaveAttribute("open");
  fireEvent.click(subscriptionsToggle);
  expect(input).toHaveValue("draft-agent");
  expect(input).toBeVisible();
});

it("animates both directions and closes only after the content fades out", () => {
  const { section, summary, content, animations, animate, rerender } =
    setupAnimation();
  fireEvent.click(summary);
  expect(animate).toHaveBeenLastCalledWith(
    [
      { height: "0px", opacity: "0" },
      { height: "240px", opacity: "1" },
    ],
    { duration: 200, easing: "ease", fill: "both" },
  );
  expect(section.open).toBe(true);
  animations[0].onfinish?.();
  expect(animations[0].cancel).toHaveBeenCalledOnce();
  expect(content.style.height).toBe("");
  rerender(
    <SettingsSection title="Core" description="Core operations">
      <input aria-label="Draft" defaultValue="unsaved" />
      <p>New status message</p>
    </SettingsSection>,
  );
  expect(screen.getByText("New status message")).toBeVisible();
  expect(content.style.height).toBe("");

  screen.getByLabelText("Draft").focus();
  fireEvent.click(summary);
  expect(section.open).toBe(true);
  expect(summary).toHaveAttribute("aria-expanded", "false");
  expect(content.inert).toBe(true);
  expect(summary).toHaveFocus();
  expect(animate.mock.calls[1][0]).toEqual([
    { height: "240px", opacity: "1" },
    { height: "0px", opacity: "0" },
  ]);
  animations[1].onfinish?.();
  expect(section.open).toBe(false);
  expect(section).not.toHaveAttribute("data-closing");
  expect(screen.getByLabelText("Draft")).toHaveValue("unsaved");
});

it("reverses from the current height and ignores a cancelled animation", () => {
  const { section, summary, content, animations, animate, measure, unmount } =
    setupAnimation();
  fireEvent.click(summary);
  measure.mockReturnValueOnce({ height: 95 } as DOMRect);
  content.style.opacity = "0.4";
  fireEvent.click(summary);
  expect(animations[0].cancel).toHaveBeenCalledOnce();
  expect(animate.mock.calls[1][0]).toEqual([
    { height: "95px", opacity: "0.4" },
    { height: "0px", opacity: "0" },
  ]);
  measure.mockReturnValueOnce({ height: 95 } as DOMRect);
  fireEvent.click(summary);
  expect(animations[1].cancel).toHaveBeenCalledOnce();
  expect(animate.mock.calls[2][0]).toEqual([
    { height: "95px", opacity: "0.4" },
    { height: "240px", opacity: "1" },
  ]);
  animations[1].onfinish?.();
  expect(section.open).toBe(true);
  expect(summary).toHaveAttribute("aria-expanded", "true");
  expect(content.inert).toBe(false);
  unmount();
  expect(animations[2].cancel).toHaveBeenCalledOnce();
});

it("switches immediately when reduced motion is requested", () => {
  const { section, summary, animations, animate } = setupAnimation();
  fireEvent.click(summary);
  vi.mocked(window.matchMedia).mockReturnValue({
    matches: true,
  } as MediaQueryList);
  fireEvent.click(summary);
  expect(section.open).toBe(false);
  expect(animations[0].cancel).toHaveBeenCalledOnce();
  expect(animate).toHaveBeenCalledOnce();
  fireEvent.click(summary);
  expect(section.open).toBe(true);
  expect(animate).toHaveBeenCalledOnce();
});
