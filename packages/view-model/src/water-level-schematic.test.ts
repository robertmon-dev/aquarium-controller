import type { FloatsMetricsDto, FloodStatus, WaterLevelMetricsDto } from "@aquarium/api-client";
import { translator } from "@aquarium/i18n";
import { describe, expect, it } from "vitest";
import { waterLevelSchematic } from "./water-level-schematic";

const t = translator("en");

const healthy: WaterLevelMetricsDto = {
  sump_mechanical: { wet: true, faulty: false },
  sump_biological: { wet: true, faulty: false },
  sump_pump: { wet: true, faulty: false },
  main_tank: { wet: true, faulty: false },
  sump_reserve: { wet: true, faulty: false },
  sump_return_level: { wet: true, faulty: false },
  reservoir_ready: { wet: true, faulty: false },
  reservoir_full: { wet: false, faulty: false },
  sensors_healthy: true,
};

const floats: FloatsMetricsDto = {
  available: true,
  sump_min: "ok",
  sump_max: "ok",
  reservoir_min: "ok",
  reservoir_max: "ok",
  power_suspect: false,
  suspect_sensors: [],
};

describe("waterLevelSchematic", () => {
  it("groups the sensors into chambers from the bottom up", () => {
    const { chambers } = waterLevelSchematic(healthy, undefined, undefined, t);

    expect(chambers.main_tank.sensors.map((s) => s.role)).toEqual(["main_tank"]);
    expect(chambers.sump_return.sensors.map((s) => s.label)).toEqual(["low", "operating"]);
    expect(chambers.reservoir.sensors.map((s) => s.label)).toEqual([
      "bottom",
      "water change",
      "full",
    ]);
  });

  it("names each sensor state in words", () => {
    const { chambers } = waterLevelSchematic(
      { ...healthy, sump_biological: { wet: true, faulty: true } },
      undefined,
      undefined,
      t,
    );

    expect(chambers.main_tank.sensors[0]).toMatchObject({ state: "wet", stateLabel: "wet" });
    expect(chambers.reservoir.sensors[2]).toMatchObject({ state: "dry", stateLabel: "dry" });
    expect(chambers.sump_biological.sensors[0]).toMatchObject({
      state: "faulty",
      stateLabel: "faulty",
    });
  });

  it("fills a chamber up to its highest wet sensor", () => {
    const { chambers } = waterLevelSchematic(
      { ...healthy, sump_return_level: { wet: false, faulty: false } },
      undefined,
      undefined,
      t,
    );

    expect(chambers.reservoir.fill).toBe("reservoir_ready");
    expect(chambers.sump_return.fill).toBe("sump_pump");
    expect(chambers.main_tank.fill).toBe("main_tank");
  });

  it("leaves a chamber empty when no sensor in it is wet", () => {
    const { chambers } = waterLevelSchematic(
      {
        ...healthy,
        sump_reserve: { wet: false, faulty: false },
        reservoir_ready: { wet: false, faulty: false },
      },
      undefined,
      undefined,
      t,
    );

    expect(chambers.reservoir.fill).toBeNull();
  });

  it("marks the fill unknown in a chamber with a faulty sensor", () => {
    const { chambers } = waterLevelSchematic(
      { ...healthy, reservoir_full: { wet: false, faulty: true } },
      undefined,
      undefined,
      t,
    );

    expect(chambers.reservoir.fill).toBe("unknown");
    expect(chambers.sump_return.fill).toBe("sump_return_level");
  });

  it("reports healthy and sensors-off states", () => {
    expect(waterLevelSchematic(healthy, undefined, undefined, t)).toMatchObject({
      title: "water level",
      status: "ok",
      statusLabel: "healthy",
      available: true,
    });
    expect(
      waterLevelSchematic({ ...healthy, sensors_healthy: false }, undefined, undefined, t),
    ).toMatchObject({
      status: "off",
      statusLabel: "sensors off",
    });
  });

  it("counts faulty sensors in the status", () => {
    const one = waterLevelSchematic(
      { ...healthy, main_tank: { wet: true, faulty: true } },
      undefined,
      undefined,
      t,
    );
    const two = waterLevelSchematic(
      {
        ...healthy,
        main_tank: { wet: true, faulty: true },
        sump_pump: { wet: false, faulty: true },
      },
      undefined,
      undefined,
      t,
    );

    expect(one).toMatchObject({ status: "degraded", statusLabel: "1 sensor faulty" });
    expect(two).toMatchObject({ status: "degraded", statusLabel: "2 sensors faulty" });
  });

  it("hides every state while the levels are unavailable", () => {
    const data = waterLevelSchematic({ ...healthy, available: false }, undefined, undefined, t);

    expect(data).toMatchObject({ available: false, status: "off", statusLabel: "no data" });
    for (const chamber of Object.values(data.chambers)) {
      expect(chamber.fill).toBe("unknown");
      for (const sensor of chamber.sensors) {
        expect(sensor).toMatchObject({ state: "unknown", stateLabel: null });
      }
    }
  });

  it("blames the expander when it is unreachable or rejected", () => {
    const unreachable = waterLevelSchematic(
      { ...healthy, available: false, expander: { state: "unreachable", restores: 0 } },
      undefined,
      undefined,
      t,
    );
    const rejected = waterLevelSchematic(
      { ...healthy, available: false, expander: { state: "rejected", restores: 2 } },
      undefined,
      undefined,
      t,
    );
    const ready = waterLevelSchematic(
      { ...healthy, available: false, expander: { state: "ready", restores: 0 } },
      undefined,
      undefined,
      t,
    );

    expect(unreachable).toMatchObject({ status: "degraded", statusLabel: "expander unreachable" });
    expect(rejected).toMatchObject({ status: "degraded", statusLabel: "expander rejected" });
    expect(ready).toMatchObject({ status: "off", statusLabel: "no data" });
  });

  it("draws no floats when the controller reports none", () => {
    const { chambers } = waterLevelSchematic(healthy, undefined, undefined, t);

    for (const chamber of Object.values(chambers)) {
      expect(chamber.floats).toEqual([]);
    }
  });

  it("places the floats below and above the level sensors, lifted while the level is good", () => {
    const { chambers } = waterLevelSchematic(healthy, floats, undefined, t);

    expect(chambers.sump_return.floats.map((f) => f.role)).toEqual(["sump_min", "sump_max"]);
    expect(chambers.sump_return.floats.map((f) => f.label)).toEqual(["float min", "float max"]);
    expect(chambers.sump_return.floats.map((f) => [f.state, f.stateLabel])).toEqual([
      ["ok", "up"],
      ["ok", "down"],
    ]);
    expect(chambers.reservoir.floats.map((f) => [f.state, f.stateLabel])).toEqual([
      ["ok", "up"],
      ["ok", "down"],
    ]);
    expect(chambers.reservoir.floats.map((f) => f.role)).toEqual([
      "reservoir_min",
      "reservoir_max",
    ]);
    expect(chambers.main_tank.floats).toEqual([]);
    expect(chambers.sump_mechanical.floats).toEqual([]);
    expect(chambers.sump_biological.floats).toEqual([]);
  });

  it("names where a tripped float hangs", () => {
    const { chambers } = waterLevelSchematic(
      healthy,
      { ...floats, reservoir_max: "tripped", sump_min: "tripped" },
      undefined,
      t,
    );

    expect(chambers.reservoir.floats[1]).toMatchObject({ state: "tripped", stateLabel: "up" });
    expect(chambers.sump_return.floats[0]).toMatchObject({ state: "tripped", stateLabel: "down" });
  });

  it("hides float states without readings", () => {
    const unavailable = waterLevelSchematic(healthy, { ...floats, available: false }, undefined, t);
    const suspect = waterLevelSchematic(healthy, { ...floats, power_suspect: true }, undefined, t);
    const missing = waterLevelSchematic(healthy, { ...floats, sump_min: null }, undefined, t);

    for (const data of [unavailable, suspect]) {
      for (const chamber of Object.values(data.chambers)) {
        for (const float of chamber.floats) {
          expect(float).toMatchObject({ state: "unknown", stateLabel: null });
        }
      }
    }
    expect(missing.chambers.sump_return.floats[0]).toMatchObject({
      state: "unknown",
      stateLabel: null,
    });
    expect(missing.chambers.sump_return.floats[1]?.state).toBe("ok");
    expect(missing.chambers.reservoir.floats.map((f) => f.state)).toEqual(["ok", "ok"]);
  });

  it("raises the water to a tripped maximum float", () => {
    const { chambers } = waterLevelSchematic(healthy, { ...floats, sump_max: "tripped" }, undefined, t);

    expect(chambers.sump_return.fill).toBe("sump_max");
  });

  it("keeps water at a minimum float that reads ok", () => {
    const dry = {
      ...healthy,
      sump_pump: { wet: false, faulty: false },
      sump_return_level: { wet: false, faulty: false },
    };

    expect(waterLevelSchematic(dry, floats, undefined, t).chambers.sump_return.fill).toBe("sump_min");
    expect(
      waterLevelSchematic(dry, { ...floats, sump_min: "tripped" }, undefined, t).chambers.sump_return.fill,
    ).toBeNull();
  });

  it("still marks the fill unknown with a faulty sensor despite the floats", () => {
    const { chambers } = waterLevelSchematic(
      { ...healthy, sump_pump: { wet: true, faulty: true } },
      { ...floats, sump_max: "tripped" },
      undefined,
      t,
    );

    expect(chambers.sump_return.fill).toBe("unknown");
  });

  it("places no probes without flood data", () => {
    expect(waterLevelSchematic(healthy, undefined, undefined, t).probes).toEqual([]);
  });

  it("places a probe under the sump and one under the reservoir", () => {
    const flood: FloodStatus = { probes: { reservoir: false, sump: false }, latched: false };
    const { probes } = waterLevelSchematic(healthy, undefined, flood, t);

    expect(probes).toMatchObject([
      { zone: "sump", label: "flood probe", state: "dry", stateLabel: "dry" },
      { zone: "reservoir", label: "flood probe", state: "dry", stateLabel: "dry" },
    ]);
  });

  it("marks a flooded probe", () => {
    const flood: FloodStatus = { probes: { reservoir: true, sump: false }, latched: false };
    const { probes } = waterLevelSchematic(healthy, undefined, flood, t);

    expect(probes).toMatchObject([
      { zone: "sump", state: "dry", stateLabel: "dry" },
      { zone: "reservoir", state: "flooded", stateLabel: "flooded" },
    ]);
  });

  it("leaves the probes unknown without a reading", () => {
    const { probes } = waterLevelSchematic(
      healthy,
      undefined,
      { probes: null, latched: true },
      t,
    );

    expect(probes).toMatchObject([
      { zone: "sump", state: "unknown", stateLabel: null },
      { zone: "reservoir", state: "unknown", stateLabel: null },
    ]);
  });

  it("does not take the lockout for a probe state", () => {
    const flood: FloodStatus = { probes: { reservoir: false, sump: false }, latched: true };
    const { probes } = waterLevelSchematic(healthy, undefined, flood, t);

    expect(probes.map((probe) => probe.state)).toEqual(["dry", "dry"]);
  });

  it("keeps the card status on the sensors while a probe is flooded", () => {
    const flood: FloodStatus = { probes: { reservoir: true, sump: true }, latched: true };

    expect(waterLevelSchematic(healthy, undefined, flood, t)).toMatchObject({
      status: "ok",
      statusLabel: "healthy",
    });
  });

  it("speaks polish", () => {
    const pl = translator("pl");
    const { chambers } = waterLevelSchematic(healthy, undefined, undefined, pl);

    expect(chambers.reservoir.sensors.map((s) => s.label)).toEqual(["dno", "podmiana", "pełny"]);
    expect(chambers.main_tank.sensors[0]?.stateLabel).toBe("woda");

    const withFloats = waterLevelSchematic(healthy, floats, undefined, pl);
    expect(withFloats.chambers.sump_return.floats[1]?.label).toBe("pływak max");
    expect(withFloats.chambers.sump_return.floats[0]?.stateLabel).toBe("w górze");

    const flood: FloodStatus = { probes: { reservoir: true, sump: false }, latched: false };
    const { probes } = waterLevelSchematic(healthy, undefined, flood, pl);
    expect(probes[0]?.label).toBe("sonda zalania");
    expect(probes[1]?.stateLabel).toBe("zalanie");
  });
});
