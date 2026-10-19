// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { SettingsSection } from "./SettingsSection";

afterEach(cleanup);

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
