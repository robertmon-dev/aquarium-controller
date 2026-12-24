import type { WaterLevelMetricsDto } from "@aquarium/api-client";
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

describe("waterLevelSchematic", () => {
  it("groups the sensors into chambers from the bottom up", () => {
    const { chambers } = waterLevelSchematic(healthy, t);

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
      t,
    );

    expect(chambers.reservoir.fill).toBe(1);
    expect(chambers.sump_return.fill).toBe(0);
    expect(chambers.main_tank.fill).toBe(0);
  });

  it("leaves a chamber empty when no sensor in it is wet", () => {
    const { chambers } = waterLevelSchematic(
      {
        ...healthy,
        sump_reserve: { wet: false, faulty: false },
        reservoir_ready: { wet: false, faulty: false },
      },
      t,
    );

    expect(chambers.reservoir.fill).toBeNull();
  });

  it("marks the fill unknown in a chamber with a faulty sensor", () => {
    const { chambers } = waterLevelSchematic(
      { ...healthy, reservoir_full: { wet: false, faulty: true } },
      t,
    );

    expect(chambers.reservoir.fill).toBe("unknown");
    expect(chambers.sump_return.fill).toBe(1);
  });

  it("reports healthy and sensors-off states", () => {
    expect(waterLevelSchematic(healthy, t)).toMatchObject({
      title: "water level",
      status: "ok",
      statusLabel: "healthy",
      available: true,
    });
    expect(waterLevelSchematic({ ...healthy, sensors_healthy: false }, t)).toMatchObject({
      status: "off",
      statusLabel: "sensors off",
    });
  });

  it("counts faulty sensors in the status", () => {
    const one = waterLevelSchematic({ ...healthy, main_tank: { wet: true, faulty: true } }, t);
    const two = waterLevelSchematic(
      {
        ...healthy,
        main_tank: { wet: true, faulty: true },
        sump_pump: { wet: false, faulty: true },
      },
      t,
    );

    expect(one).toMatchObject({ status: "degraded", statusLabel: "1 sensor faulty" });
    expect(two).toMatchObject({ status: "degraded", statusLabel: "2 sensors faulty" });
  });

  it("hides every state while the levels are unavailable", () => {
    const data = waterLevelSchematic({ ...healthy, available: false }, t);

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
      t,
    );
    const rejected = waterLevelSchematic(
      { ...healthy, available: false, expander: { state: "rejected", restores: 2 } },
      t,
    );
    const ready = waterLevelSchematic(
      { ...healthy, available: false, expander: { state: "ready", restores: 0 } },
      t,
    );

    expect(unreachable).toMatchObject({ status: "degraded", statusLabel: "expander unreachable" });
    expect(rejected).toMatchObject({ status: "degraded", statusLabel: "expander rejected" });
    expect(ready).toMatchObject({ status: "off", statusLabel: "no data" });
  });

  it("speaks polish", () => {
    const pl = translator("pl");
    const { chambers } = waterLevelSchematic(healthy, pl);

    expect(chambers.reservoir.sensors.map((s) => s.label)).toEqual(["dno", "podmiana", "pełny"]);
    expect(chambers.main_tank.sensors[0]?.stateLabel).toBe("woda");
  });
});
