// @vitest-environment jsdom

import { beforeEach, describe, expect, it } from "vitest";
import {
  loadProxyViewPreferences,
  saveProxyViewPreferences,
} from "./proxyViewPreferences";

describe("proxy view preferences", () => {
  beforeEach(() => window.localStorage.clear());

  it("restores the last availability filter and sort mode", () => {
    saveProxyViewPreferences({
      availability: "available",
      groupByProfile: { "profile-1": "Selected Group" },
      sort: "delay",
    });

    expect(loadProxyViewPreferences()).toEqual({
      availability: "available",
      groupByProfile: { "profile-1": "Selected Group" },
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
      groupByProfile: {},
      sort: "name",
    });
  });

  it("migrates preferences saved before group selection was persisted", () => {
    window.localStorage.setItem(
      "clasht.proxy-view-preferences.v1",
      JSON.stringify({ availability: "available", sort: "delay" }),
    );

    expect(loadProxyViewPreferences()).toEqual({
      availability: "available",
      groupByProfile: {},
      sort: "delay",
    });
  });
});
