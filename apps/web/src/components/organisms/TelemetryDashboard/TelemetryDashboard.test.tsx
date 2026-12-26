import type { FloatsMetricsDto, TankTelemetryDto } from "@aquarium/api-client";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TelemetryDashboard } from "./TelemetryDashboard";

function snapshot(overrides: Partial<TankTelemetryDto> = {}): TankTelemetryDto {
  return {
    timestamp_epoch_s: 1_750_000_000,
    system_mode: "normal",
    system_health: {
      uptime_seconds: 3600,
      wifi_rssi_dbm: -57,
      free_heap_kb: 180,
    },
    temperature: {
      tank_celsius: 26.5,
      sump_celsius: 26,
      sensors_healthy: true,
    },
    filtration: {
      flow_rate_lph: 420,
      flow_ok: true,
      filter_relay_active: true,
    },
    co2: {
      solenoid_open: false,
      current_ph: 6.85,
      ph_electrode_health: 0.94,
      reason: "outside_window",
      mode: "auto",
      manual_lock: false,
      ph_latched: false,
      available: true,
    },
    tds: { ppm: 412.5, ec_us_cm: 825 },
    ato: {
      sump_water_low: false,
      reservoir_empty: false,
      pump_active: false,
      last_fill_duration_ms: 4200,
    },
    lighting: {
      profile: "daylight",
      channels: { red_pct: 40, green_pct: 40, blue_pct: 40, white_pct: 60 },
      override_active: false,
      available: true,
    },
    water_level: {
      sump_mechanical: { wet: true, faulty: false },
      sump_biological: { wet: true, faulty: false },
      sump_pump: { wet: true, faulty: false },
      main_tank: { wet: true, faulty: false },
      sump_reserve: { wet: false, faulty: false },
      sump_return_level: { wet: true, faulty: false },
      reservoir_ready: { wet: true, faulty: false },
      reservoir_full: { wet: false, faulty: false },
      sensors_healthy: true,
    },
    heaters: {
      tank: {
        active: false,
        mode: "auto",
        fault: null,
        override_expires_in_s: null,
        target_celsius: 27,
      },
      sump: {
        active: false,
        mode: "auto",
        fault: null,
        override_expires_in_s: null,
        target_celsius: 26,
      },
    },
    pumps: {
      return: true,
      uv: true,
      makeup: false,
      drain: false,
      operation_kind: null,
      operation_state: "idle",
      circulation_starved: false,
      level_sensors_suspect: false,
    },
    leak_detected: false,
    ...overrides,
  };
}

function renderDashboard(dto: TankTelemetryDto) {
  return render(
    <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
      <TelemetryDashboard snapshot={dto} />
    </LocaleProvider>,
  );
}

describe("TelemetryDashboard", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("puts the water level schematic first and the co2 controls next to it", async () => {
    const { container } = render(
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <TelemetryDashboard snapshot={snapshot()}>
          <p>co2 panel</p>
        </TelemetryDashboard>
      </LocaleProvider>,
    );

    const panel = await screen.findByText("co2 panel");
    const [water, co2] = Array.from(
      container.querySelector(".metric-grid")?.children ?? [],
    );
    expect(water?.classList.contains("dashboard-lead")).toBe(true);
    expect(water?.textContent).toContain("water level");
    expect(co2?.classList.contains("dashboard-lead")).toBe(true);
    expect(co2?.contains(panel)).toBe(true);
  });

  it("names every water level sensor state on the schematic", async () => {
    const dto = snapshot();
    dto.water_level.sump_biological = { wet: true, faulty: true };
    renderDashboard(dto);

    expect(await screen.findByText("1 sensor faulty")).toBeTruthy();
    expect(screen.getAllByText("wet", { selector: "text" })).toHaveLength(5);
    expect(screen.getAllByText("dry", { selector: "text" })).toHaveLength(2);
    expect(screen.getByText("faulty", { selector: "text" })).toBeTruthy();
  });

  it("shows the tank temperature as the hero value", async () => {
    renderDashboard(snapshot());

    await waitFor(() => expect(screen.getByText("26.50")).toBeTruthy());
    expect(screen.getByText("°C")).toBeTruthy();
  });

  it("raises an alert when a leak is detected", async () => {
    renderDashboard(snapshot({ leak_detected: true }));

    await waitFor(() =>
      expect(screen.getAllByRole("alert").length).toBeGreaterThan(0),
    );
  });

  it("stays quiet when there is no leak", async () => {
    renderDashboard(snapshot());

    await waitFor(() => expect(screen.getByText("26.50")).toBeTruthy());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("names known and unknown storage records and warns about pump overrides", async () => {
    const dto = snapshot();
    dto.system_health.storage_records = [
      { record: "pump_ovr", state: "unreadable" },
      { record: "future_record", state: "damaged" },
    ];
    renderDashboard(dto);

    expect(
      await screen.findByText(/pump overrides, future_record/),
    ).toBeTruthy();
    expect(screen.getByText(/Check the return pump and UV modes/)).toBeTruthy();
  });

  it("puts the co2 card it is given into the grid", async () => {
    render(
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <TelemetryDashboard snapshot={snapshot()}>
          <p>co2 controls</p>
        </TelemetryDashboard>
      </LocaleProvider>,
    );

    expect(await screen.findByText("co2 controls")).toBeTruthy();
  });

  it("shows the float card only when the controller reports floats", async () => {
    const floats: FloatsMetricsDto = {
      available: true,
      sump_min: "tripped",
      sump_max: "ok",
      reservoir_min: "ok",
      reservoir_max: "ok",
      power_suspect: false,
      suspect_sensors: [],
    };
    const { unmount } = renderDashboard(snapshot({ floats }));

    expect(await screen.findByText("tripped: sump min")).toBeTruthy();
    unmount();

    renderDashboard(snapshot());
    await waitFor(() => expect(screen.getByText("26.50")).toBeTruthy());
    expect(screen.queryByText("float switches")).toBeNull();
  });

  it("shows the flood probes card when the controller reports them", async () => {
    renderDashboard(
      snapshot({
        flood: { probes: { reservoir: false, sump: true }, latched: true },
      }),
    );

    expect(await screen.findByText("flooded: under sump")).toBeTruthy();
  });

  it("shows the supervision card and names a stalled loop", async () => {
    const dto = snapshot();
    dto.system_health.watchdog = {
      state: "stalled",
      loops: [
        {
          name: "pumps",
          silent_ms: 3000,
          max_silent_ms: 3000,
          budget_ms: 2000,
        },
      ],
    };
    renderDashboard(dto);

    expect(await screen.findByText("stalled: pumps")).toBeTruthy();
    expect(screen.getByText("supervision")).toBeTruthy();
  });

  it("shows tile statuses as dots with the label in a tooltip and a legend next to the temperature", async () => {
    const { container } = renderDashboard(
      snapshot({
        flood: { probes: { reservoir: true, sump: false }, latched: true },
      }),
    );

    const label = await screen.findByText("flooded: under barrel");
    const dot = label.closest(".status--dot-only");
    expect(dot?.getAttribute("data-tooltip")).toBe("flooded: under barrel");
    expect(dot?.getAttribute("tabindex")).toBe("0");
    expect(
      container.querySelector(
        ".metric-grid > :not(.dashboard-lead) .status-label",
      ),
    ).toBeNull();

    const legend = screen.getByRole("list", { name: "status legend" });
    expect(legend.textContent).toBe("workingneeds attentionoff or no data");
  });

  it("stacks the co2 card under the water card and stretches the last tile on four columns", async () => {
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        disconnect() {}
      },
    );
    const real = window.getComputedStyle.bind(window);
    vi.spyOn(window, "getComputedStyle").mockImplementation((element, pseudo) =>
      element.classList.contains("metric-grid")
        ? ({ gridTemplateColumns: "260px 260px 260px 260px" } as CSSStyleDeclaration)
        : real(element, pseudo),
    );

    const { container } = render(
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <TelemetryDashboard snapshot={snapshot()}>
          <p>co2 panel</p>
        </TelemetryDashboard>
      </LocaleProvider>,
    );

    await screen.findByText("co2 panel");
    const grid = container.querySelector<HTMLElement>(".metric-grid");
    await waitFor(() =>
      expect((grid?.children[1] as HTMLElement).style.gridColumn).toBe("1 / span 2"),
    );
    const stretched = container.querySelector<HTMLElement>(".dashboard-stretch");
    expect(stretched?.style.gridColumn).toBe("span 2");
    expect(stretched?.textContent).toContain("supervision");
  });
});
