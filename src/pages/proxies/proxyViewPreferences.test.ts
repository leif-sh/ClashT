// @vitest-environment jsdom

import { beforeEach, describe, expect, it } from "vitest";
import {
  loadProxyViewPreferences,
  saveProxyViewPreferences,
} from "./proxyViewPreferences";

describe("proxy view preferences", () => {
  beforeEach(() => window.localStorage.clear());

  it("restores the last availability filter and sort mode", () => {
    saveProxyViewPreferences({ availability: "available", sort: "delay" });

    expect(loadProxyViewPreferences()).toEqual({
      availability: "available",
      sort: "delay",
    });
  });

  it("ignores invalid persisted values", () => {
    window.localStorage.setItem(
      "clasht.proxy-view-preferences.v1",
      JSON.stringify({ availability: "broken", sort: "fastest" }),
    );

    expect(loadProxyViewPreferences()).toEqual({
      availability: "all",
      sort: "name",
    });
  });
});
