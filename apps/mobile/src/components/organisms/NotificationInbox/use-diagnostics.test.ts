import type { IncidentKind } from "@aquarium/api-client";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { diagnose, diagnosticsRoute } from "./use-diagnostics";

const navigate = vi.hoisted(() => vi.fn<(href: string) => void>());

vi.mock("expo-router", () => ({ router: { navigate } }));

const KINDS: readonly IncidentKind[] = [
  "telemetry_missing",
  "leak",
  "temperature_high",
  "temperature_low",
  "temperature_probe_lost",
  "ph_latched",
  "heater_probe_divergence",
  "heater_sensor_fault",
  "heater_over_temperature",
  "heater_output_fault",
  "circulation_starved",
  "return_held",
  "level_sensors_suspect",
  "expander_unavailable",
  "float_tripped",
  "floats_power_suspect",
  "floats_unavailable",
  "float_sensor_mismatch",
  "flood_lockout",
  "barrel_fault",
  "co2_valve_fault",
  "storage_fault",
  "controller_restarted",
  "debug",
];

describe("diagnostics routing", () => {
  beforeEach(() => navigate.mockClear());

  it("resolves every incident kind to a known route or none", () => {
    expect(KINDS).toHaveLength(24);
    for (const kind of KINDS) {
      expect(["/", "/debug", null]).toContain(diagnosticsRoute(kind));
    }
  });

  it("maps specific kinds", () => {
    expect(diagnosticsRoute("telemetry_missing")).toBeNull();
    expect(diagnosticsRoute("debug")).toBe("/debug");
    expect(diagnosticsRoute("leak")).toBe("/");
    expect(diagnosticsRoute("temperature_high")).toBe("/");
  });

  it("navigates to the route for the incident kind", () => {
    diagnose("debug");
    expect(navigate).toHaveBeenCalledWith("/debug");
  });

  it("stays put when the target is the hosting screen", () => {
    diagnose("telemetry_missing");
    expect(navigate).not.toHaveBeenCalled();
  });
});
