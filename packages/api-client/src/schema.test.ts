import { describe, expect, it } from "vitest";
import { assertTelemetry } from "./schema";

const valid = {
  timestamp_epoch_s: 1,
  system_mode: "normal",
  system_health: { uptime_seconds: 5, wifi_rssi_dbm: -50, free_heap_kb: 100 },
  temperature: {
    tank_celsius: 25.5,
    sump_celsius: null,
    sensors_healthy: true,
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
  heaters: {
    tank: {
      active: true,
      mode: "auto",
      fault: null,
      override_expires_in_s: null,
      target_celsius: 26,
    },
    sump: {
      active: false,
      mode: "manual_off",
      fault: "sensor_fault",
      override_expires_in_s: 120,
      target_celsius: 25,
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
  water_level: {
    sump_mechanical: { wet: false, faulty: false },
    sump_biological: { wet: false, faulty: false },
    sump_pump: { wet: true, faulty: false },
    main_tank: { wet: false, faulty: false },
    sump_reserve: { wet: true, faulty: false },
    sump_return_level: { wet: true, faulty: false },
    reservoir_ready: { wet: true, faulty: false },
    reservoir_full: { wet: false, faulty: false },
    sensors_healthy: true,
    available: true,
  },
  lighting: {
    profile: "daylight",
    channels: { red_pct: 10, green_pct: 10, blue_pct: 25, white_pct: 60 },
    override_active: false,
    available: true,
  },
  leak_detected: false,
};

describe("assertTelemetry", () => {
  it("accepts a run mode and older firmware without one", () => {
    expect(assertTelemetry({ ...valid, run_mode: "debug" }).run_mode).toBe(
      "debug",
    );
    expect(assertTelemetry(valid).run_mode).toBeUndefined();
  });

  it("rejects an unknown run mode", () => {
    expect(() => assertTelemetry({ ...valid, run_mode: "turbo" })).toThrow(
      /run_mode/,
    );
  });

  it("accepts the level expander state and telemetry from firmware without it", () => {
    expect(assertTelemetry(valid).water_level.expander).toBeUndefined();

    const expander = { state: "unreachable", restores: 2 };
    expect(
      assertTelemetry({ ...valid, water_level: { ...valid.water_level, expander } }).water_level
        .expander,
    ).toEqual(expander);

    expect(() =>
      assertTelemetry({
        ...valid,
        water_level: { ...valid.water_level, expander: { state: "ready" } },
      }),
    ).toThrow();
  });

  it("accepts the last restart and the watchdog block, and frames without them", () => {
    const system_health = {
      ...valid.system_health,
      last_reset: {
        reason: "task_watchdog",
        unexpected: true,
        stalled_loop: "future_loop",
        boot_id: 3,
      },
      watchdog: {
        state: "armed",
        loops: [{ name: "flood", silent_ms: 100, max_silent_ms: 300, budget_ms: 2000 }],
      },
    };
    const parsed = assertTelemetry({ ...valid, system_health });
    expect(parsed.system_health.last_reset?.stalled_loop).toBe("future_loop");
    expect(parsed.system_health.watchdog?.loops).toHaveLength(1);
    expect(assertTelemetry(valid).system_health.watchdog).toBeUndefined();
    expect(
      assertTelemetry({
        ...valid,
        system_health: { ...valid.system_health, last_reset: null, watchdog: null },
      }).system_health.watchdog,
    ).toBeNull();
  });

  it("preserves both flood inputs and rejects partial readings", () => {
    const flood = { latched: true, probes: { reservoir: true, sump: false } };
    expect(assertTelemetry({ ...valid, flood }).flood).toEqual(flood);
    expect(() => assertTelemetry({ ...valid, flood: { ...flood, probes: { sump: true } } })).toThrow();
  });

  const reservoir = {
    ro_valve: true,
    booster: true,
    tap_valve: false,
    mixer: true,
    phase: "dosing",
    tds_ppm: 148.5,
    target_tds_ppm: 150,
    elapsed_s: 600,
    water_change_active: false,
    held_after_reboot: false,
    auto_latched: false,
    fault: null,
    supervision: "active",
    last_result: "completed",
  };

  it("accepts telemetry without a reservoir section from older firmware", () => {
    expect(assertTelemetry(valid).reservoir).toBeUndefined();
  });

  it("accepts a reservoir section", () => {
    expect(assertTelemetry({ ...valid, reservoir }).reservoir?.phase).toBe(
      "dosing",
    );
  });

  it("checks the dosing inlet and individual relay diagnostics", () => {
    const relay = { on: false, blocked_by: "interlock", output_error: true };
    const channels = {
      ro_valve: relay,
      booster: relay,
      tap_valve: relay,
      mixer: relay,
    };
    const sample = { ...reservoir, dosing_water: "tap", channels };
    const telemetry = assertTelemetry({ ...valid, reservoir: sample });
    expect(telemetry.reservoir?.channels?.ro_valve.output_error).toBe(true);
    expect(() =>
      assertTelemetry({
        ...valid,
        reservoir: { ...sample, dosing_water: "mixer" },
      }),
    ).toThrow(/reservoir\.dosing_water/);

    const broken = { ...channels, mixer: { ...relay, blocked_by: "unknown" } };
    expect(() =>
      assertTelemetry({ ...valid, reservoir: { ...sample, channels: broken } }),
    ).toThrow(/reservoir\.channels\.mixer\.blocked_by/);
  });

  it("accepts an unreadable fault record", () => {
    expect(
      assertTelemetry({
        ...valid,
        reservoir: { ...reservoir, fault: "unreadable" },
      }).reservoir?.fault,
    ).toBe("unreadable");
  });

  it("names the malformed reservoir field", () => {
    expect(() =>
      assertTelemetry({
        ...valid,
        reservoir: { ...reservoir, phase: "boiling" },
      }),
    ).toThrow(/reservoir\.phase/);
  });

  it("accepts a snapshot carrying the fields the app reads", () => {
    expect(assertTelemetry(valid).timestamp_epoch_s).toBe(1);
    expect(assertTelemetry(valid).system_health.storage_records).toBeUndefined();
  });

  it("keeps storage record names and falls back to unreadable for a new state", () => {
    const first = { record: "cal_rec", state: "damaged" };
    const snapshot = {
      ...valid,
      system_health: {
        ...valid.system_health,
        storage_records: [
          first,
          { record: "future_record", state: "future_state" },
        ],
      },
    };

    expect(assertTelemetry(snapshot).system_health.storage_records).toEqual([
      first,
      { record: "future_record", state: "unreadable" },
    ]);
  });

  it("accepts an unreadable wifi signal as null", () => {
    const snapshot = {
      ...valid,
      system_health: { ...valid.system_health, wifi_rssi_dbm: null },
    };

    expect(assertTelemetry(snapshot).system_health.wifi_rssi_dbm).toBeNull();
  });

  it("accepts a null tank temperature", () => {
    const snapshot = {
      ...valid,
      temperature: { ...valid.temperature, tank_celsius: null },
    };

    expect(assertTelemetry(snapshot).temperature.tank_celsius).toBeNull();
  });

  it("rejects a snapshot missing the temperature block", () => {
    const { temperature, ...rest } = valid;
    void temperature;

    expect(() => assertTelemetry(rest)).toThrow(/temperature/);
  });

  it("rejects a snapshot missing the heaters block", () => {
    const { heaters, ...rest } = valid;
    void heaters;

    expect(() => assertTelemetry(rest)).toThrow(/heaters/);
  });

  it("rejects a snapshot missing the pumps block", () => {
    const { pumps, ...rest } = valid;
    void pumps;

    expect(() => assertTelemetry(rest)).toThrow(/pumps/);
  });

  it("rejects an unknown operation state", () => {
    expect(() =>
      assertTelemetry({
        ...valid,
        pumps: { ...valid.pumps, operation_state: "flooding" },
      }),
    ).toThrow(/pumps\.operation_state/);
  });

  it("accepts pumps from firmware without the starved or suspect flags", () => {
    const { circulation_starved, level_sensors_suspect, ...pumps } =
      valid.pumps;
    void circulation_starved;
    void level_sensors_suspect;

    expect(assertTelemetry({ ...valid, pumps }).pumps.return).toBe(true);
  });

  it("accepts the pump hold, storage and supervision flags", () => {
    const snapshot = {
      ...valid,
      pumps: {
        ...valid.pumps,
        return_held_after_drain: true,
        invalidation_pending: false,
        supervision: "unavailable",
      },
    };

    expect(assertTelemetry(snapshot).pumps.supervision).toBe("unavailable");
  });

  it("rejects an unknown supervision state", () => {
    expect(() =>
      assertTelemetry({
        ...valid,
        pumps: { ...valid.pumps, supervision: "maybe" },
      }),
    ).toThrow(/pumps\.supervision/);
  });

  it("accepts water levels that are not available yet", () => {
    const snapshot = {
      ...valid,
      water_level: {
        ...valid.water_level,
        sump_pump: { wet: false, faulty: false },
        sensors_healthy: false,
        available: false,
      },
    };

    expect(assertTelemetry(snapshot).water_level.available).toBe(false);
  });

  it("accepts water levels from firmware without the availability flag", () => {
    const { available, ...water_level } = valid.water_level;
    void available;

    expect(
      assertTelemetry({ ...valid, water_level }).water_level.sensors_healthy,
    ).toBe(true);
  });

  it("accepts temperature with and without the availability flag", () => {
    const { temperature } = valid;

    expect(
      assertTelemetry({
        ...valid,
        temperature: { ...temperature, available: false },
      }).temperature.available,
    ).toBe(false);
    expect(assertTelemetry(valid).temperature.available).toBeUndefined();
  });

  it("rejects a non-boolean temperature availability", () => {
    expect(() =>
      assertTelemetry({
        ...valid,
        temperature: { ...valid.temperature, available: "no" },
      }),
    ).toThrow(/temperature\.available/);
  });

  it("rejects a non-boolean water level availability", () => {
    expect(() =>
      assertTelemetry({
        ...valid,
        water_level: { ...valid.water_level, available: "no" },
      }),
    ).toThrow(/water_level\.available/);
  });

  it("rejects a non-boolean suspect harness flag", () => {
    expect(() =>
      assertTelemetry({
        ...valid,
        pumps: { ...valid.pumps, level_sensors_suspect: "yes" },
      }),
    ).toThrow(/pumps\.level_sensors_suspect/);
  });

  it("rejects an unknown heater mode", () => {
    const snapshot = {
      ...valid,
      heaters: {
        ...valid.heaters,
        tank: { ...valid.heaters.tank, mode: "turbo" },
      },
    };

    expect(() => assertTelemetry(snapshot)).toThrow(/heaters\.tank\.mode/);
  });

  it("accepts a heater whose output could not be driven", () => {
    const snapshot = {
      ...valid,
      heaters: {
        ...valid.heaters,
        tank: { ...valid.heaters.tank, active: true, fault: "output_error" },
      },
    };

    expect(assertTelemetry(snapshot)).toBe(snapshot);
  });

  it("rejects an unknown system mode", () => {
    expect(() => assertTelemetry({ ...valid, system_mode: "on_fire" })).toThrow(
      /system_mode/,
    );
  });

  it("ignores extra fields a newer firmware may add", () => {
    expect(() =>
      assertTelemetry({ ...valid, future_sensor: { ok: true } }),
    ).not.toThrow();
  });

  it("reads the co2 valve state", () => {
    expect(assertTelemetry(valid).co2.reason).toBe("outside_window");
    expect(
      assertTelemetry({ ...valid, co2: { ...valid.co2, reason: null } }).co2
        .reason,
    ).toBeNull();
  });

  it("keeps a co2 reason this client does not know yet", () => {
    expect(
      assertTelemetry({ ...valid, co2: { ...valid.co2, reason: "too_dark" } })
        .co2.reason,
    ).toBe("too_dark");
  });

  it("rejects a co2 reason that is empty or not a string", () => {
    expect(() =>
      assertTelemetry({ ...valid, co2: { ...valid.co2, reason: "" } }),
    ).toThrow(/co2\.reason/);
    expect(() =>
      assertTelemetry({ ...valid, co2: { ...valid.co2, reason: 7 } }),
    ).toThrow(/co2\.reason/);
  });

  it("reads the co2 valve fault, or none", () => {
    expect(
      assertTelemetry({
        ...valid,
        co2: { ...valid.co2, fault: "output_error" },
      }).co2.fault,
    ).toBe("output_error");
    expect(
      assertTelemetry({ ...valid, co2: { ...valid.co2, fault: null } }).co2
        .fault,
    ).toBeNull();
    expect(assertTelemetry(valid).co2.fault).toBeUndefined();
  });

  it("rejects an unknown co2 valve fault", () => {
    expect(() =>
      assertTelemetry({ ...valid, co2: { ...valid.co2, fault: "on_fire" } }),
    ).toThrow(/co2\.fault/);
  });

  it("reads the pumps_unsupervised reason", () => {
    expect(
      assertTelemetry({
        ...valid,
        co2: { ...valid.co2, reason: "pumps_unsupervised" },
      }).co2.reason,
    ).toBe("pumps_unsupervised");
  });

  it("reads the flood_unavailable reason", () => {
    expect(
      assertTelemetry({
        ...valid,
        co2: { ...valid.co2, reason: "flood_unavailable" },
      }).co2.reason,
    ).toBe("flood_unavailable");
  });

  it("accepts a co2 block from firmware that predates the valve loop", () => {
    const old = assertTelemetry({
      ...valid,
      co2: {
        solenoid_open: false,
        current_ph: 6.85,
        drop_checker_ph_target: null,
        ph_electrode_health: 0.94,
      },
    }).co2;

    expect(old.available).toBeUndefined();
    expect(old.mode).toBeUndefined();
    expect(old.reason).toBeUndefined();
  });

  it("rejects an unknown co2 mode", () => {
    expect(() =>
      assertTelemetry({ ...valid, co2: { ...valid.co2, mode: "bogus" } }),
    ).toThrow(/co2\.mode/);
  });
});

describe("the minimum free stack", () => {
  const health = (extra: object) => ({ ...valid, system_health: { ...valid.system_health, ...extra } });

  it("is kept when the controller reports it", () => {
    expect(assertTelemetry(health({ min_free_stack_kb: 24 })).system_health.min_free_stack_kb).toBe(24);
    expect(assertTelemetry(health({ min_free_stack_kb: null })).system_health.min_free_stack_kb).toBeNull();
    expect(() => assertTelemetry(health({ min_free_stack_kb: "low" }))).toThrow();
  });
});

describe("heater faults", () => {
  it("accept a divergence of the two probes", () => {
    const heater = { active: false, mode: "auto", fault: "probe_divergence", override_expires_in_s: null, target_celsius: 27 };
    expect(() => assertTelemetry({ ...valid, heaters: { tank: heater, sump: heater } })).not.toThrow();
  });

  it("keeps the drained state and a full operation in the pump telemetry", () => {
    const parsed = assertTelemetry({
      ...valid,
      pumps: {
        ...valid.pumps,
        operation_kind: "full_fill",
        operation_state: "refilling",
        system_drained: true,
      },
    });

    expect(parsed.pumps.operation_kind).toBe("full_fill");
    expect(parsed.pumps.system_drained).toBe(true);
  });
});
