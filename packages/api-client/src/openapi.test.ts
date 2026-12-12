import { describe, expect, it, vi } from "vitest";
import spec from "../openapi.json";
import { createClient, type DeviceClient } from "./client";
import { EVENTS_PATH } from "./config";
import type { FetchImpl } from "./transport";

interface Call {
  method: string;
  path: string;
}

const device = { host: "10.0.0.2", port: 80, token: "tok" };
const origin = "http://10.0.0.2:80";

const body = <T>(): T => ({}) as T;

const everyMethod: {
  [K in keyof DeviceClient]: (client: DeviceClient) => Promise<unknown>;
} = {
  telemetry: (c) => c.telemetry(),
  resetFlood: (c) => c.resetFlood(),
  health: (c) => c.health(),
  lightingOverride: (c) => c.lightingOverride(),
  setLightingOverride: (c) => c.setLightingOverride(body()),
  clearLightingOverride: (c) => c.clearLightingOverride(),
  lightingSchedule: (c) => c.lightingSchedule(6),
  lightingPalette: (c) => c.lightingPalette(),
  patchLightingPalette: (c) => c.patchLightingPalette(body()),
  sumpLight: (c) => c.sumpLight(),
  setSumpLight: (c) => c.setSumpLight(body()),
  co2: (c) => c.co2(),
  co2Settings: (c) => c.co2Settings(),
  patchCo2Settings: (c) => c.patchCo2Settings(body()),
  setCo2Override: (c) => c.setCo2Override(body()),
  clearCo2Override: (c) => c.clearCo2Override(),
  setCo2Lock: (c) => c.setCo2Lock(body()),
  clearCo2PhLatch: (c) => c.clearCo2PhLatch(),
  probeVoltages: (c) => c.probeVoltages(),
  calibration: (c) => c.calibration(),
  patchCalibration: (c) => c.patchCalibration(body()),
  heaters: (c) => c.heaters(),
  heaterSettings: (c) => c.heaterSettings(),
  patchHeaterSettings: (c) => c.patchHeaterSettings(body()),
  setHeaterOverride: (c) => c.setHeaterOverride("tank", body()),
  clearHeaterOverride: (c) => c.clearHeaterOverride("tank"),
  pumps: (c) => c.pumps(),
  pumpSettings: (c) => c.pumpSettings(),
  patchPumpSettings: (c) => c.patchPumpSettings(body()),
  setPumpOverride: (c) => c.setPumpOverride("return", body()),
  clearPumpOverride: (c) => c.clearPumpOverride("uv"),
  resetPumpRuntime: (c) => c.resetPumpRuntime("drain"),
  startTopOff: (c) => c.startTopOff(body()),
  resumeTopOff: (c) => c.resumeTopOff(),
  cancelTopOff: (c) => c.cancelTopOff(),
  startWaterChange: (c) => c.startWaterChange(body()),
  resumeWaterChange: (c) => c.resumeWaterChange(),
  cancelWaterChange: (c) => c.cancelWaterChange(),
  startFullDrain: (c) => c.startFullDrain(body()),
  resumeFullDrain: (c) => c.resumeFullDrain(),
  cancelFullDrain: (c) => c.cancelFullDrain(),
  clearDrained: (c) => c.clearDrained(),
  startFullFill: (c) => c.startFullFill(body()),
  resumeFullFill: (c) => c.resumeFullFill(),
  cancelFullFill: (c) => c.cancelFullFill(),
};

const paths: Record<string, Record<string, unknown>> = spec.paths;

function documented({ method, path }: Call): boolean {
  return Object.entries(paths).some(([template, item]) => {
    const pattern = new RegExp(`^${template.replace(/\{[^}]+\}/g, "[^/]+")}$`);
    return pattern.test(path) && item[method.toLowerCase()] !== undefined;
  });
}

async function callOf(
  run: (client: DeviceClient) => Promise<unknown>,
): Promise<Call> {
  const fetchImpl = vi.fn<FetchImpl>(
    async () => new Response(null, { status: 204 }),
  );
  await run(createClient({ device, fetchImpl })).catch(() => undefined);

  const [url, init] = fetchImpl.mock.calls[0]!;
  return { method: init?.method ?? "GET", path: url.slice(origin.length) };
}

describe("openapi.json", () => {
  it.each(Object.entries(everyMethod))(
    "documents the route %s calls",
    async (_name, run) => {
      const call = await callOf(run);

      expect(documented(call), `${call.method} ${call.path}`).toBe(true);
    },
  );

  it("documents the event stream", () => {
    expect(documented({ method: "GET", path: EVENTS_PATH })).toBe(true);
  });
});
