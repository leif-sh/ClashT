// @vitest-environment jsdom

import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import "../../shared/i18n";
import type { TrafficSample } from "../../shared/api/monitoring";
import {
  recentTrafficSamples,
  TrafficSummary,
  TRAFFIC_WINDOW_MS,
} from "./TrafficSummary";

afterEach(cleanup);

function sample(observedAt: number, sequence: number): TrafficSample {
  return {
    session_id: "session",
    sequence,
    observed_at: new Date(observedAt).toISOString(),
    upload_bytes_per_second: 1_024,
    download_bytes_per_second: 2_048,
    upload_total_bytes: 4_096,
    download_total_bytes: 8_192,
  };
}

describe("TrafficSummary", () => {
  it("keeps only the latest ten minutes and six hundred samples", () => {
    const now = Date.now();
    const samples = Array.from({ length: 605 }, (_, index) =>
      sample(now - (604 - index) * 1_000, index),
    );
    samples.unshift(sample(now - TRAFFIC_WINDOW_MS - 1, 999));

    const recent = recentTrafficSamples(samples, now);

    expect(recent).toHaveLength(600);
    expect(recent[0].sequence).toBe(5);
    expect(recent.at(-1)?.sequence).toBe(604);
  });

  it("shows cumulative download and upload totals with a fixed time range", () => {
    const now = Date.now();
    render(
      <TrafficSummary
        samples={[sample(now - 1_000, 1), sample(now, 2)]}
        connectionCount={3}
        phase="live"
      />,
    );

    expect(screen.getByText(/8 KiB/)).toBeInTheDocument();
    expect(screen.getByText(/4 KiB/)).toBeInTheDocument();
    expect(screen.getByText(/10 minutes ago/i)).toBeInTheDocument();
    expect(screen.getByText(/^Now$/i)).toBeInTheDocument();
  });
});
