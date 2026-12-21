import { baseUrl, clocks, type Transport } from "@aquarium/api-client";
import { sealingDevice } from "@aquarium/api-client/testing";
import { memoryAdapter } from "@aquarium/i18n/adapter";
import { LocaleProvider } from "@aquarium/i18n/use-locale";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CalibrationPanel } from "./CalibrationPanel";

const device = { host: "10.0.0.2", port: 80, token: "tok" };

const calibration = {
  ph: { neutral_volts: 1.5, acid_volts: 1.67748, calibrated_at_celsius: 25 },
  makeup_tank_celsius: 25,
  tds_factor: 1,
};

function json(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

function routes(
  probeVolts: number | null,
  tdsReferencePpm?: number,
  calibrationUnread = false,
): Transport["fetchImpl"] {
  return (url) => {
    if (url.endsWith("/api/probe")) {
      return Promise.resolve(
        json({
          ph: probeVolts,
          tds: 0.9,
          tds_reference_ppm: tdsReferencePpm,
          sampled_at_epoch_s: 1_750_000_000,
        }),
      );
    }

    if (url.endsWith("/api/calibration")) {
      return Promise.resolve(json(calibration));
    }

    return Promise.resolve(
      json({
        timestamp_epoch_s: 1_750_000_000,
        system_health: {
          uptime_seconds: 1,
          wifi_rssi_dbm: null,
          free_heap_kb: 100,
          storage_records: calibrationUnread
            ? [{ record: "cal_rec", state: "damaged" }]
            : [],
        },
        co2: {
          current_ph: 6.85,
          ph_electrode_health: 0.94,
          solenoid_open: false,
          reason: "outside_window",
          mode: "auto",
          manual_lock: false,
          ph_latched: false,
          available: true,
        },
        tds:
          tdsReferencePpm === undefined
            ? { ppm: 400, ec_us_cm: 800 }
            : { ppm: null, ec_us_cm: null },
      }),
    );
  };
}

function transportWith(
  probeVolts: number | null,
  tdsReferencePpm?: number,
  calibrationUnread = false,
) {
  clocks.forget(baseUrl(device));
  const fetchImpl = vi.fn<Transport["fetchImpl"]>(
    routes(probeVolts, tdsReferencePpm, calibrationUnread),
  );

  return {
    transport: {
      device,
      fetchImpl: sealingDevice(fetchImpl, device.token),
    },
    fetchImpl,
  };
}

function liveDevice() {
  clocks.forget(baseUrl(device));
  let frozenAt: number | null = null;

  const fetchImpl = vi.fn((url: string) => {
    if (url.endsWith("/api/probe")) {
      const stamp = frozenAt ?? Math.floor(Date.now() / 1000);
      return Promise.resolve(
        json({ ph: 1.52, tds: 0.9, sampled_at_epoch_s: stamp }),
      );
    }

    return routes(1.52)(url);
  });

  return {
    transport: {
      device,
      fetchImpl: sealingDevice(fetchImpl, device.token),
    },
    freeze: (offsetSeconds = 0) => {
      frozenAt = Math.floor(Date.now() / 1000) + offsetSeconds;
    },
  };
}

async function advance(seconds: number) {
  for (let i = 0; i < seconds; i++) {
    await act(() => vi.advanceTimersByTimeAsync(1_000));
  }
}

function neutralInput(): HTMLInputElement {
  const input = document.querySelector<HTMLInputElement>(
    'input[name="neutralVolts"]',
  );
  if (!input) throw new Error("no neutral volts input");
  return input;
}

function renderPanel(transport: Transport, locked = false) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });

  return render(
    <QueryClientProvider client={client}>
      <LocaleProvider adapter={memoryAdapter({ stored: "en", system: "en" })}>
        <CalibrationPanel transport={transport} locked={locked} />
      </LocaleProvider>
    </QueryClientProvider>,
  );
}

describe("CalibrationPanel", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows the recovery notice for an incomplete calibration", async () => {
    const { transport } = transportWith(1.52, undefined, true);
    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));
    expect(await screen.findByText(/Probe calibration is incomplete/)).toBeTruthy();
  });

  it("captures a stable reading the device is still refreshing", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { transport } = liveDevice();

    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));
    await advance(8);

    fireEvent.click(screen.getByText("capture as 7.00"));

    await waitFor(() => expect(neutralInput().value).toBe("1.5200"));
  });

  it("refuses to capture a stable reading that went stale before the click", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { transport, freeze } = liveDevice();

    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));
    await advance(8);

    freeze();
    await advance(15);

    fireEvent.click(screen.getByText("capture as 7.00"));
    await advance(1);

    expect(neutralInput().value).not.toBe("1.5200");
  });

  it("discards a future-dated reading even after the clock catches up", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { transport, freeze } = liveDevice();
    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));
    await advance(8);

    freeze(5);
    await advance(6);
    fireEvent.click(screen.getByText("capture as 7.00"));

    expect(neutralInput().value).not.toBe("1.5200");
    expect(screen.getByText("capture as 7.00").closest("button")?.disabled).toBe(
      true,
    );
  });

  it("does not poll the probe while it is collapsed", async () => {
    const { transport, fetchImpl } = transportWith(1.52);

    renderPanel(transport);

    await waitFor(() =>
      expect(screen.getByText("calibrate probes")).toBeTruthy(),
    );

    const probed = fetchImpl.mock.calls.filter(([url]) =>
      String(url).endsWith("/api/probe"),
    );
    expect(probed).toHaveLength(0);
  });

  it("shows the live probe voltage once expanded", async () => {
    const { transport } = transportWith(1.52);

    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));

    await waitFor(() => expect(screen.getByText("1.5200 V")).toBeTruthy());
  });

  it("refuses to capture a point while the reading is still settling", async () => {
    const { transport } = transportWith(1.52);

    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));

    const capture = await screen.findByText("capture as 7.00");

    await waitFor(() =>
      expect(screen.getAllByText("settling…")).toHaveLength(2),
    );
    expect(capture.closest("button")?.disabled).toBe(true);
  });

  it("marks a reading the device stopped refreshing as stale", async () => {
    const { transport } = transportWith(1.52);

    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));

    await waitFor(() =>
      expect(screen.getAllByText(/last read \d+s ago/).length).toBeGreaterThan(
        0,
      ),
    );
  });

  it("keeps the TDS correction factor when the reference reading is stale", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(1_750_000_060_000);
    const { transport } = transportWith(1.52);
    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));

    await screen.findByText("400 ppm");
    await screen.findAllByText(/last read 60s ago/);
    const factor = screen.getByLabelText<HTMLInputElement>("correction factor");
    await waitFor(() => expect(Number(factor.value)).toBe(1));
    fireEvent.change(screen.getByLabelText("reference solution ppm"), {
      target: { value: "800" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "fills in the factor from the current reading" }),
    );

    expect(Number(factor.value)).toBe(1);
  });

  it("reports a disconnected probe instead of showing a voltage", async () => {
    const { transport } = transportWith(null);

    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));

    await waitFor(() =>
      expect(screen.getByText("probe not connected")).toBeTruthy(),
    );
  });

  it("restores TDS from a fresh diagnostic even when its factor equals the default", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(1_750_000_001_000);
    const { transport, fetchImpl } = transportWith(1.52, 400);
    renderPanel(transport);
    fireEvent.click(await screen.findByText("calibrate probes"));

    const factor =
      await screen.findByLabelText<HTMLInputElement>("correction factor");
    await waitFor(() => expect(Number(factor.value)).toBe(1));
    fireEvent.change(screen.getByLabelText("reference solution ppm"), {
      target: { value: "400" },
    });
    const calculate = screen.getByRole<HTMLButtonElement>("button", {
      name: "fills in the factor from the current reading",
    });
    await waitFor(() => expect(calculate.disabled).toBe(false));
    fireEvent.click(calculate);
    fireEvent.click(screen.getByRole("button", { name: "save calibration" }));

    await waitFor(() => {
      const request = fetchImpl.mock.calls.find(
        ([, init]) => init?.method === "PATCH",
      );
      expect(request).toBeDefined();
      expect(JSON.parse(String(request?.[1]?.body))).toEqual({
        ph: null,
        makeup_tank_celsius: null,
        tds_factor: 1,
      });
    });
  });

  it("keeps saving disabled in Debug mode", async () => {
    const { transport } = transportWith(1.5);
    renderPanel(transport, true);

    fireEvent.click(
      await screen.findByRole("button", { name: "calibrate probes" }),
    );

    const save = await screen.findByRole("button", { name: "save calibration" });
    expect(save).toHaveProperty("disabled", true);
    expect(
      screen.getByText("unavailable in Debug mode; use the Debug screen"),
    ).toBeTruthy();
  });
});
