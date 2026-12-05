import type { FloatsMetricsDto } from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import { floatsCard } from "./floats";
import { EM_DASH } from "./format";

const t = translator("en");

const healthy: FloatsMetricsDto = {
  available: true,
  sump_min: "ok",
  sump_max: "ok",
  reservoir_min: "ok",
  reservoir_max: "ok",
  power_suspect: false,
  suspect_sensors: [],
};

function card(floats: Partial<FloatsMetricsDto>) {
  return floatsCard({ floats: { ...healthy, ...floats } }, t);
}

describe("floatsCard", () => {
  it("has no card when the controller reports no floats", () => {
    expect(floatsCard({}, t)).toBeNull();
  });

  it("lists the four floats as ok when all are in place", () => {
    const result = card({});

    expect(result?.status).toBe("ok");
    expect(result?.statusLabel).toBe("all ok");
    expect(result?.title).toBe("float switches");
    expect(result?.metrics).toEqual([
      { label: "sump min", value: "ok", state: "success" },
      { label: "sump max", value: "ok", state: "success" },
      { label: "barrel min", value: "ok", state: "success" },
      { label: "barrel max", value: "ok", state: "success" },
    ]);
  });

  it("names a single tripped float and marks its row", () => {
    const result = card({ sump_max: "tripped" });

    expect(result?.status).toBe("degraded");
    expect(result?.statusLabel).toBe("tripped: sump max");
    expect(result?.metrics[1]).toEqual({
      label: "sump max",
      value: "tripped",
      state: "error",
    });
  });

  it("counts several tripped floats", () => {
    const result = card({ sump_min: "tripped", reservoir_min: "tripped" });

    expect(result?.statusLabel).toBe("2 tripped");
  });

  it("reports lost float power before the tripped floats", () => {
    const result = card({
      sump_min: "tripped",
      sump_max: "tripped",
      reservoir_min: "tripped",
      reservoir_max: "tripped",
      power_suspect: true,
    });

    expect(result?.status).toBe("degraded");
    expect(result?.statusLabel).toBe("float power lost");
  });

  it("dashes every float and hides suspects while the floats are unavailable", () => {
    const result = card({
      available: false,
      sump_min: null,
      sump_max: null,
      reservoir_min: null,
      reservoir_max: null,
      suspect_sensors: ["sump_pump"],
    });

    expect(result?.status).toBe("degraded");
    expect(result?.statusLabel).toBe("floats unavailable");
    expect(result?.metrics.map((metric) => metric.value)).toEqual([
      EM_DASH,
      EM_DASH,
      EM_DASH,
      EM_DASH,
    ]);
  });

  it("dashes a float without a reading", () => {
    const result = card({ reservoir_max: null });

    expect(result?.metrics[3]).toEqual({ label: "barrel max", value: EM_DASH });
  });

  it("names suspect level sensors and keeps an unknown one raw", () => {
    const result = card({
      suspect_sensors: ["sump_pump", "reservoir_full", "future_sensor" as never, "toString" as never],
    });

    expect(result?.status).toBe("degraded");
    expect(result?.statusLabel).toBe("level sensor suspect");
    expect(result?.metrics[4]).toEqual({
      label: "suspect sensors",
      value: "pump, reservoir full, future_sensor, toString",
      state: "warning",
    });
  });

  it("keeps the tripped float as the label when a sensor is also suspect", () => {
    const result = card({ sump_min: "tripped", suspect_sensors: ["sump_pump"] });

    expect(result?.statusLabel).toBe("tripped: sump min");
  });

  it("hides suspect sensors while float power is lost", () => {
    const result = card({ power_suspect: true, suspect_sensors: ["sump_pump"] });

    expect(result?.metrics).toHaveLength(4);
  });
});
