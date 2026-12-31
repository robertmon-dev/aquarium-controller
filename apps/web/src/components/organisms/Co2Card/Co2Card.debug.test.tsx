import {
  baseUrl,
  clocks,
  type Co2MetricsDto,
  type Transport,
} from "@aquarium/api-client";
import { sealingDevice } from "@aquarium/api-client/testing";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Co2Card } from "./Co2Card";

const device = { host: "10.0.0.2", port: 80, token: "tok" };

const metrics: Co2MetricsDto = {
  solenoid_open: false,
  current_ph: 6.85,
  ph_electrode_health: 0.94,
  reason: "outside_window",
  mode: "auto",
  manual_lock: false,
  ph_latched: false,
  available: true,
};

function renderCard(locked: boolean) {
  const fetchImpl = vi.fn<Transport["fetchImpl"]>(() =>
    Promise.resolve(new Response("", { status: 404 })),
  );
  clocks.forget(baseUrl(device));
  const transport: Transport = {
    device,
    fetchImpl: sealingDevice(fetchImpl, device.token),
  };
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });

  render(
    <QueryClientProvider client={client}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <Co2Card transport={transport} metrics={metrics} locked={locked} />
      </LocaleProvider>
    </QueryClientProvider>,
  );

  return fetchImpl;
}

describe("Co2Card in Debug mode", () => {
  it("asks for CO2 status when the same metrics are not locked", async () => {
    const fetchImpl = renderCard(false);

    await waitFor(() =>
      expect(
        fetchImpl.mock.calls.some(([url]) => url.endsWith("/api/co2")),
      ).toBe(true),
    );
  });

  it("keeps the pH reading, drops every control and never asks for CO2 status", async () => {
    const fetchImpl = renderCard(true);

    expect(
      await screen.findByText("unavailable in Debug mode; use the Debug screen"),
    ).toBeTruthy();
    expect(screen.getByText("6.85")).toBeTruthy();
    expect(screen.getByText("94%")).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(fetchImpl).not.toHaveBeenCalled();
  });
});
