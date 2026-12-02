import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { MetricList } from "./MetricList";

afterEach(cleanup);

it("shows a metric with a badge colour inside a badge", () => {
  render(<MetricList metrics={[{ label: "wifi", value: "-75 dBm", badge: "danger" }, { label: "uptime", value: "3m" }]} />);
  expect(screen.getByText("-75 dBm").className).toContain("badge--danger");
  expect(screen.getByText("3m").className).not.toContain("badge");
});
