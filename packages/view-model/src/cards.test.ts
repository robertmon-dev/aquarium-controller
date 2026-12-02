import type { TankTelemetryDto } from "@aquarium/api-client";
import { describe, expect, it } from "vitest";
import {
  atoCard,
  filtrationCard,
  lightingCard,
  pumpsCard,
  systemCard,
  tdsCard,
  temperatureCard,
} from "./cards";
import { translator } from "@aquarium/i18n";
import { EM_DASH } from "./format";

const t = translator("en");

const snapshot: TankTelemetryDto = {
  timestamp_epoch_s: 1,
  system_mode: "normal",
  system_health: {
    uptime_seconds: 3700,
    wifi_rssi_dbm: -54,
    free_heap_kb: 8302,
    min_free_stack_kb: 24,
  },
  temperature: {
    tank_celsius: 25.5,
    sump_celsius: 25.1,
    sensors_healthy: true,
  },
  filtration: { flow_rate_lph: 640, flow_ok: true, filter_relay_active: true },
  co2: {
    solenoid_open: true,
    current_ph: 6.8,
    ph_electrode_health: 0.93,
    reason: null,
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
    channels: { red_pct: 10, green_pct: 10, blue_pct: 25, white_pct: 60 },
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
      active: true,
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
};

describe("temperatureCard", () => {
  it("puts the tank reading in the hero slot", () => {
    const card = temperatureCard(snapshot, t);

    expect(card.heroValue).toBe("25.50");
    expect(card.heroUnit).toBe("°C");
    expect(card.status).toBe("ok");
  });

  it("reads as off when the sensors are disabled, not as zero", () => {
    const card = temperatureCard(
      {
        ...snapshot,
        temperature: {
          ...snapshot.temperature,
          tank_celsius: null,
          sump_celsius: null,
          sensors_healthy: false,
        },
      },
      t,
    );

    expect(card.heroValue).toBe("—");
    expect(card.status).toBe("off");
    expect(card.statusLabel).toBe("sensors off");
  });

  it("lists target, heater and sump as metrics", () => {
    const labels = temperatureCard(snapshot, t).metrics.map((m) => m.label);

    expect(labels).toEqual(["target", "heater", "sump"]);
  });
});

describe("filtrationCard", () => {
  it("is ok when flow is ok", () => {
    expect(filtrationCard(snapshot, t).status).toBe("ok");
  });

  it("is degraded when flow is not ok but the pump relay is on", () => {
    const card = filtrationCard(
      {
        ...snapshot,
        filtration: {
          flow_rate_lph: 0,
          flow_ok: false,
          filter_relay_active: true,
        },
      },
      t,
    );

    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe("no flow");
  });

  it("is off when there is no reading at all", () => {
    const card = filtrationCard(
      {
        ...snapshot,
        filtration: {
          flow_rate_lph: null,
          flow_ok: false,
          filter_relay_active: false,
        },
      },
      t,
    );

    expect(card.status).toBe("off");
  });
});

describe("atoCard", () => {
  it("is degraded when the reservoir is empty", () => {
    const card = atoCard(
      {
        ...snapshot,
        ato: { ...snapshot.ato, reservoir_empty: true },
      },
      t,
    );

    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe("reservoir empty");
  });

  it("shows no level data instead of a low sump or an empty reservoir", () => {
    const card = atoCard(
      {
        ...snapshot,
        ato: { ...snapshot.ato, sump_water_low: false, reservoir_empty: false },
        water_level: {
          ...snapshot.water_level,
          sensors_healthy: false,
          available: false,
        },
      },
      t,
    );

    expect(card.status).toBe("off");
    expect(card.statusLabel).toBe("no data");
    expect(card.metrics.find((m) => m.label === "sump low")?.value).toBe(
      EM_DASH,
    );
    expect(card.metrics.find((m) => m.label === "reservoir")?.value).toBe(
      EM_DASH,
    );
  });

  it("formats the last fill from milliseconds", () => {
    const value = atoCard(snapshot, t).metrics.find(
      (m) => m.label === "last fill",
    )?.value;

    expect(value).toBe("4s");
  });
});

describe("lightingCard", () => {
  it("reports the profile and both channels", () => {
    const card = lightingCard(snapshot, t);

    expect(card.statusLabel).toBe("daylight");
    expect(card.metrics.find((m) => m.label === "R / G / B / W")?.value).toBe(
      "R 10 · G 10 · B 25 · W 60 %",
    );
  });

  it("is degraded while an override is active, so it reads as not on schedule", () => {
    const card = lightingCard(
      {
        ...snapshot,
        lighting: { ...snapshot.lighting, override_active: true },
      },
      t,
    );

    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe("override");
  });

  it("reads as off with no channel levels while the lighting loop is not running", () => {
    const card = lightingCard(
      { ...snapshot, lighting: { ...snapshot.lighting, available: false } },
      t,
    );

    expect(card.status).toBe("off");
    expect(card.statusLabel).toBe("no data");
    expect(card.metrics.find((m) => m.label === "R / G / B / W")?.value).toBe(
      EM_DASH,
    );
    expect(card.metrics.find((m) => m.label === "profile")?.value).toBe(
      EM_DASH,
    );
  });

  it("shows the sump light with its remaining time while it is on", () => {
    const card = lightingCard(
      {
        ...snapshot,
        sump_light: { on: true, expires_in_s: 1800, available: true },
      },
      t,
    );

    expect(card.metrics.find((m) => m.label === "sump light")?.value).toBe(
      "on · 30m 00s",
    );
  });

  it("shows the sump light as off", () => {
    const card = lightingCard(
      {
        ...snapshot,
        sump_light: { on: false, expires_in_s: null, available: true },
      },
      t,
    );

    expect(card.metrics.find((m) => m.label === "sump light")?.value).toBe(
      "off",
    );
  });

  it("leaves the sump light out when it is absent or unavailable", () => {
    const absent = lightingCard(snapshot, t);
    const unavailable = lightingCard(
      {
        ...snapshot,
        sump_light: { on: false, expires_in_s: null, available: false },
      },
      t,
    );

    expect(absent.metrics.some((m) => m.label === "sump light")).toBe(false);
    expect(unavailable.metrics.some((m) => m.label === "sump light")).toBe(
      false,
    );
  });
});

describe("systemCard", () => {
  it("formats heap in mebibytes once PSRAM is live", () => {
    const value = systemCard(snapshot, t).metrics.find(
      (m) => m.label === "free heap",
    )?.value;

    expect(value).toBe("8.1 MiB");
  });

  it("shows the lowest free stack, or a dash for firmware that does not report it", () => {
    const stack = (data: TankTelemetryDto) =>
      systemCard(data, t).metrics.find((m) => m.label === "min free stack")?.value;
    const older = { ...snapshot.system_health };
    delete older.min_free_stack_kb;

    expect(stack(snapshot)).toBe("24 KiB");
    expect(stack({ ...snapshot, system_health: older })).toBe("—");
  });

  it("is degraded outside normal mode", () => {
    expect(
      systemCard({ ...snapshot, system_mode: "maintenance" }, t).status,
    ).toBe("degraded");
  });
});

describe("tdsCard", () => {
  it("shows parts per million alongside conductivity", () => {
    const card = tdsCard(snapshot, t);

    expect(card.metrics.find((m) => m.label === "TDS")?.value).toBe("413 ppm");
    expect(card.metrics.find((m) => m.label === "conductivity")?.value).toBe(
      "825 \u00b5S/cm",
    );
    expect(card.status).toBe("ok");
  });

  it("is off with no reading rather than showing a zero", () => {
    const card = tdsCard(
      { ...snapshot, tds: { ppm: null, ec_us_cm: null } },
      t,
    );

    expect(card.status).toBe("off");
    expect(card.metrics[0]?.value).toBe(EM_DASH);
  });

  it("flags a reading past the rated range instead of presenting it as healthy", () => {
    const card = tdsCard(
      { ...snapshot, tds: { ppm: 1100, ec_us_cm: 2200 } },
      t,
    );

    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe(t("cards.tds.beyondRange"));
  });

  it("treats the rated maximum itself as healthy", () => {
    const card = tdsCard(
      { ...snapshot, tds: { ppm: 1000, ec_us_cm: 2000 } },
      t,
    );

    expect(card.status).toBe("ok");
  });

  it("reports a dry probe as a real zero", () => {
    const card = tdsCard({ ...snapshot, tds: { ppm: 0, ec_us_cm: 0 } }, t);

    expect(card.status).toBe("ok");
    expect(card.metrics[0]?.value).toBe("0 ppm");
  });
});

describe("pumpsCard", () => {
  it("reads as circulating when the return pump runs", () => {
    const card = pumpsCard(snapshot, t);

    expect(card.status).toBe("ok");
    expect(card.statusLabel).toBe("circulating");
    expect(card.metrics.map((metric) => metric.value)).toEqual([
      "on",
      "on",
      "off",
      "off",
    ]);
  });

  it("is degraded when circulation stopped", () => {
    const card = pumpsCard(
      { ...snapshot, pumps: { ...snapshot.pumps, return: false, uv: false } },
      t,
    );

    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe("circulation stopped");
  });

  it("is degraded while circulation is starved or the level harness is suspect", () => {
    for (const flag of [
      { circulation_starved: true },
      { level_sensors_suspect: true },
    ]) {
      const card = pumpsCard(
        { ...snapshot, pumps: { ...snapshot.pumps, ...flag } },
        t,
      );

      expect(card.status).toBe("degraded");
      expect(card.statusLabel).toBe("circulating");
    }
  });

  it("is degraded while the return is held, storage lags or supervision is unavailable", () => {
    for (const flag of [
      { return_held_after_drain: true },
      { invalidation_pending: true },
      { supervision: "unavailable" as const },
    ]) {
      const card = pumpsCard(
        { ...snapshot, pumps: { ...snapshot.pumps, ...flag } },
        t,
      );

      expect(card.status).toBe("degraded");
    }

    for (const supervision of ["active", "off"] as const) {
      expect(
        pumpsCard({ ...snapshot, pumps: { ...snapshot.pumps, supervision } }, t)
          .status,
      ).toBe("ok");
    }
  });

  it("names a missing watchdog in the pump card", () => {
    const pumps = { ...snapshot.pumps, supervision: "unavailable" as const };

    expect(pumpsCard({ ...snapshot, pumps }, t).statusLabel).toBe(
      "no watchdog",
    );
    expect(
      pumpsCard({ ...snapshot, pumps }, translator("pl")).statusLabel,
    ).toBe("brak watchdoga");
  });

  it("reads missing flags from older firmware as clear", () => {
    const { circulation_starved, level_sensors_suspect, ...pumps } =
      snapshot.pumps;
    void circulation_starved;
    void level_sensors_suspect;

    expect(pumpsCard({ ...snapshot, pumps }, t).status).toBe("ok");
  });

  it("names the water change phase", () => {
    const card = pumpsCard(
      {
        ...snapshot,
        pumps: {
          ...snapshot.pumps,
          drain: true,
          operation_kind: "water_change",
          operation_state: "draining",
        },
      },
      t,
    );

    expect(card.statusLabel).toBe("draining");
  });

  it("calls a refilling top-off a top-off", () => {
    const card = pumpsCard(
      {
        ...snapshot,
        pumps: {
          ...snapshot.pumps,
          makeup: true,
          operation_kind: "top_off",
          operation_state: "refilling",
        },
      },
      t,
    );

    expect(card.statusLabel).toBe("topping off");
  });

  it("is degraded while an operation waits to be resumed", () => {
    const card = pumpsCard(
      {
        ...snapshot,
        pumps: {
          ...snapshot.pumps,
          operation_kind: "water_change",
          operation_state: "suspended",
        },
      },
      t,
    );

    expect(card.status).toBe("degraded");
    expect(card.statusLabel).toBe("suspended");
  });
});

describe("wifi signal badge", () => {
  const badge = (wifi_rssi_dbm: number | null) =>
    systemCard({ ...snapshot, system_health: { ...snapshot.system_health, wifi_rssi_dbm } }, t).metrics.find(
      (m) => m.label === "wifi",
    )?.badge;

  it("is coloured by how well the signal carries a session", () => {
    expect([-22, -50].map(badge)).toEqual(["success", "success"]);
    expect([-51, -60].map(badge)).toEqual(["primary", "primary"]);
    expect([-61, -70].map(badge)).toEqual(["warning", "warning"]);
    expect([-71, -80, -95].map(badge)).toEqual(["danger", "danger", "danger"]);
  });

  it("is absent when the controller reports no signal", () => {
    expect(badge(null)).toBeUndefined();
  });
});
