import type { TankTelemetryDto, Transport } from "@aquarium/api-client";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { Dashboard } from "./Dashboard";

const snapshot = vi.hoisted(() => ({
  current: {} as Partial<TankTelemetryDto>,
}));

vi.mock("@aquarium/api-client", async (original) => ({
  ...(await original<typeof import("@aquarium/api-client")>()),
  useTelemetry: () => ({
    data: snapshot.current,
    error: null,
    isPending: false,
  }),
}));

vi.mock("@/providers/AppProviders", () => ({
  useDevice: () => ({
    device: null,
    transport: {
      device: { host: "10.0.0.2", port: 80, token: "tok" },
      fetchImpl: vi.fn<Transport["fetchImpl"]>(),
    },
    setDevice: vi.fn(),
    loading: false,
  }),
}));

vi.mock("@/components/organisms/TelemetryDashboard/TelemetryDashboard", () => ({
  TelemetryDashboard: ({
    tiles,
    children,
  }: {
    tiles?: ReactNode;
    children?: ReactNode;
  }) => (
    <>
      <section aria-label="tiles">{tiles}</section>
      <section aria-label="panel">{children}</section>
    </>
  ),
}));

vi.mock("@/components/organisms/Co2Card/Co2Card", () => ({
  Co2Card: ({ locked }: { locked?: boolean }) => (
    <p>{`co2 locked: ${String(locked ?? false)}`}</p>
  ),
}));

const co2 = {
  solenoid_open: false,
  current_ph: 6.85,
  ph_electrode_health: 0.94,
  available: true,
};

function renderDashboard() {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <MemoryRouter>
          <Dashboard />
        </MemoryRouter>
      </LocaleProvider>
    </QueryClientProvider>,
  );
}

describe("Dashboard", () => {
  beforeEach(() => {
    snapshot.current = {};
  });

  it("locks the CO2 card on Debug firmware and sizes it as a status tile", () => {
    snapshot.current = { run_mode: "debug", co2 };
    renderDashboard();

    const tiles = screen.getByRole("region", { name: "tiles" });
    expect(within(tiles).getByText("co2 locked: true")).toBeTruthy();
    expect(screen.getByRole("region", { name: "panel" }).textContent).toBe("");
  });

  it("leaves the CO2 card unlocked in the control panel on Normal firmware", () => {
    snapshot.current = { run_mode: "normal", co2 };
    renderDashboard();

    const panel = screen.getByRole("region", { name: "panel" });
    expect(within(panel).getByText("co2 locked: false")).toBeTruthy();
    expect(screen.getByRole("region", { name: "tiles" }).textContent).toBe("");
  });
});
