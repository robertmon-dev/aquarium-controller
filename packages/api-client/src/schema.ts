import { z } from "zod";
import type {
  ChannelStatus,
  Co2Reason,
  PumpSettings,
  PumpsStatus,
  RecordFault,
  TankTelemetryDto,
} from "./generated";
import { ApiError } from "./transport";

const heaterStatusGuard = z.object({
  active: z.boolean(),
  mode: z.enum(["auto", "manual_on", "manual_off"]),
  fault: z
    .enum([
      "sensor_fault",
      "probe_divergence",
      "over_temperature",
      "unavailable",
      "output_error",
      "low_water",
      "system_drained",
    ])
    .nullable(),
  override_expires_in_s: z.number().nullable(),
  target_celsius: z.number(),
});

const operationKindGuard = z.enum([
  "top_off",
  "water_change",
  "full_drain",
  "full_fill",
]);

const pumpsGuard = z.object({
  return: z.boolean(),
  return_confirmed: z.boolean().optional(),
  uv: z.boolean(),
  makeup: z.boolean(),
  drain: z.boolean(),
  operation_kind: operationKindGuard.nullable(),
  operation_state: z.enum([
    "idle",
    "draining",
    "settling",
    "refilling",
    "resuming",
    "suspended",
  ]),
  circulation_starved: z.boolean().optional(),
  level_sensors_suspect: z.boolean().optional(),
  return_held_after_drain: z.boolean().optional(),
  invalidation_pending: z.boolean().optional(),
  supervision: z.enum(["active", "unavailable", "off"]).optional(),
  refill_pending: z.boolean().optional(),
  system_drained: z.boolean().optional(),
});

const waterLevelEntryGuard = z.object({
  wet: z.boolean(),
  faulty: z.boolean(),
});

const levelExpanderGuard = z.object({
  state: z.string(),
  restores: z.number(),
});

const reservoirChannelGuard = z.object({
  on: z.boolean(),
  blocked_by: z
    .enum([
      "supervision_unavailable",
      "levels_unavailable",
      "leak",
      "fault",
      "interlock",
      "reservoir_full",
      "water_change",
      "duty_rest",
      "reservoir_empty",
      "tds_unavailable",
      "full_drain",
    ])
    .nullable(),
  output_error: z.boolean(),
});

const reservoirGuard = z.object({
  channels: z
    .object({
      ro_valve: reservoirChannelGuard,
      booster: reservoirChannelGuard,
      tap_valve: reservoirChannelGuard,
      mixer: reservoirChannelGuard,
    })
    .optional(),
  dosing_water: z.enum(["ro", "tap"]).optional(),
  ro_valve: z.boolean(),
  booster: z.boolean(),
  tap_valve: z.boolean(),
  mixer: z.boolean(),
  phase: z.enum(["idle", "priming", "mixing", "measuring", "dosing"]),
  tds_ppm: z.number().nullable(),
  target_tds_ppm: z.number().nullable(),
  elapsed_s: z.number(),
  water_change_active: z.boolean(),
  held_after_reboot: z.boolean(),
  auto_latched: z.boolean(),
  fault: z.enum(["overtime", "leak", "unreadable"]).nullable(),
  supervision: z.enum(["active", "unavailable", "off"]),
  last_result: z
    .enum([
      "completed",
      "off_target",
      "overtime",
      "timeout",
      "aborted",
      "tds_unavailable",
      "leak",
      "blocked",
      "interrupted_by_reboot",
    ])
    .nullable(),
});

const channelLevelsGuard = z.object({
  red_pct: z.number(),
  green_pct: z.number(),
  blue_pct: z.number(),
  white_pct: z.number(),
});

export const co2ReasonGuard = z
  .string()
  .min(1)
  .transform((reason) => reason as Co2Reason);

export const co2ModeGuard = z.enum(["auto", "manual_on", "manual_off"]);

export const co2FaultGuard = z.enum(["output_error"]);

const co2MetricsGuard = z.object({
  solenoid_open: z.boolean(),
  current_ph: z.number().nullable(),
  ph_electrode_health: z.number().nullable(),
  reason: co2ReasonGuard.nullable().optional(),
  mode: co2ModeGuard.optional(),
  manual_lock: z.boolean().optional(),
  ph_latched: z.boolean().optional(),
  lockout_unsaved: z.boolean().optional(),
  fault: co2FaultGuard.nullable().optional(),
  available: z.boolean().optional(),
});

const floatStateGuard = z.enum(["ok", "tripped"]).nullable();

const floatsGuard = z.object({
  available: z.boolean(),
  sump_min: floatStateGuard,
  sump_max: floatStateGuard,
  reservoir_min: floatStateGuard,
  reservoir_max: floatStateGuard,
  power_suspect: z.boolean(),
  suspect_sensors: z.array(z.string()),
  expander: levelExpanderGuard.optional(),
});

const telemetryGuard = z.object({
  timestamp_epoch_s: z.number(),
  system_mode: z.enum(["normal", "maintenance", "emergency_lockout"]),
  run_mode: z.enum(["normal", "debug"]).optional(),
  system_health: z.object({
    uptime_seconds: z.number(),
    wifi_rssi_dbm: z.number().nullable(),
    free_heap_kb: z.number(),
    min_free_stack_kb: z.number().nullish(),
    storage_records: z
      .array(
        z.object({
          record: z.string(),
          state: z.string().transform((state): RecordFault =>
            state === "damaged" ? "damaged" : "unreadable",
          ),
        }),
      )
      .optional(),
    last_reset: z
      .object({
        reason: z.string(),
        unexpected: z.boolean(),
        stalled_loop: z.string().nullable(),
        boot_id: z.number(),
      })
      .nullish(),
    watchdog: z
      .object({
        state: z.string(),
        loops: z.array(
          z.object({
            name: z.string(),
            silent_ms: z.number(),
            max_silent_ms: z.number(),
            budget_ms: z.number(),
          }),
        ),
      })
      .nullish(),
  }),
  temperature: z.object({
    tank_celsius: z.number().nullable(),
    sump_celsius: z.number().nullable(),
    sensors_healthy: z.boolean(),
    available: z.boolean().optional(),
  }),
  co2: co2MetricsGuard,
  heaters: z.object({
    tank: heaterStatusGuard,
    sump: heaterStatusGuard,
  }),
  pumps: pumpsGuard,
  reservoir: reservoirGuard.optional(),
  floats: floatsGuard.optional(),
  water_level: z.object({
    sump_mechanical: waterLevelEntryGuard,
    sump_biological: waterLevelEntryGuard,
    sump_pump: waterLevelEntryGuard,
    main_tank: waterLevelEntryGuard,
    sump_reserve: waterLevelEntryGuard,
    sump_return_level: waterLevelEntryGuard,
    reservoir_ready: waterLevelEntryGuard,
    reservoir_full: waterLevelEntryGuard,
    sensors_healthy: z.boolean(),
    available: z.boolean().optional(),
    expander: levelExpanderGuard.optional(),
  }),
  lighting: z.object({
    profile: z.enum(["off", "sunrise", "daylight", "sunset", "moonlight"]),
    channels: channelLevelsGuard,
    override_active: z.boolean(),
    available: z.boolean(),
  }),
  sump_light: z
    .object({
      on: z.boolean(),
      expires_in_s: z.number().nullable(),
      available: z.boolean(),
    })
    .optional(),
  flood: z
    .object({
      probes: z.object({ reservoir: z.boolean(), sump: z.boolean() }).nullable(),
      latched: z.boolean(),
    })
    .optional(),
  leak_detected: z.boolean(),
});

export function assertTelemetry(value: unknown): TankTelemetryDto {
  const result = telemetryGuard.safeParse(value);

  if (!result.success) {
    const where = result.error.issues
      .map((issue) => issue.path.join("."))
      .filter((path) => path.length > 0)
      .join(", ");

    throw new ApiError(
      "malformed",
      `device telemetry is missing or malformed fields: ${where}`,
      undefined,
      where,
    );
  }

  const snapshot = value as TankTelemetryDto;
  const storageRecords = result.data.system_health.storage_records;
  return storageRecords === undefined
    ? snapshot
    : {
        ...snapshot,
        system_health: {
          ...snapshot.system_health,
          storage_records: storageRecords,
        },
      };
}

const blocker = z.enum([
  "leak",
  "sump_low",
  "reservoir_empty",
  "tank_overflow",
  "levels_unavailable",
  "return_off",
  "sump_full",
  "recent_water_change",
  "reservoir_low",
  "water_change",
  "sump_high",
  "interlock",
  "levels_unavailable_after_drain",
  "supervision_unavailable",
  "storage_unavailable",
  "float_sump_min",
  "float_sump_max",
  "float_reservoir_min",
  "floats_unavailable",
  "system_drained",
]);

const channelStatusGuard = z.object({
  on: z.boolean(),
  mode: z.enum(["auto", "manual_off"]),
  override_expires_in_s: z.number().nullable(),
  fault: z.enum(["output_error", "unavailable"]).nullable(),
  blocked_by: blocker.nullable(),
  runtime_s: z.number(),
  runtime_reset_at: z.number().nullable(),
});

const operationRecordGuard = z.object({
  kind: operationKindGuard,
  started_at: z.number().nullable(),
  drain_ran_s: z.number(),
  settle_ran_s: z.number(),
  refill_ran_s: z.number(),
  result: z.enum([
    "completed",
    "overflow",
    "sump_full",
    "reservoir_empty",
    "aborted",
    "interrupted_by_reboot",
    "refill_timeout",
    "incomplete",
    "drain_timeout",
    "emptied",
  ]),
  resumed: z.boolean(),
  finished_at: z.number().nullable().exactOptional(),
  follow_up: z.boolean().exactOptional(),
});

const pumpsStatusGuard = z.object({
  channels: z.object({
    return: channelStatusGuard,
    uv: channelStatusGuard,
    makeup: channelStatusGuard,
    drain: channelStatusGuard,
  }),
  operation: z.object({
    kind: operationKindGuard.nullable(),
    state: pumpsGuard.shape.operation_state,
    phase: z
      .enum([
        "draining",
        "settling",
        "refilling",
        "emptying",
        "batch_pumping",
        "barrel_filling",
      ])
      .nullable(),
    batch: z.number().nullable(),
    planned_batches: z.number().nullable(),
    phase_remaining_s: z.number().nullable(),
    drain_ran_s: z.number(),
    settle_ran_s: z.number(),
    refill_ran_s: z.number(),
    drained_l: z.number().nullable(),
    refilled_l: z.number().nullable(),
  }),
  last_top_off: operationRecordGuard.nullable(),
  last_water_change: operationRecordGuard.nullable(),
  last_full_drain: operationRecordGuard.nullable(),
  last_full_fill: operationRecordGuard.nullable(),
  system_drained: z.boolean(),
  last_skipped: z
    .object({
      kind: operationKindGuard,
      index: z.number(),
      reason: z.enum(["busy", "blocked", "storage"]),
      blocked_by: blocker.nullable(),
      at: z.number().nullable(),
    })
    .nullable(),
  circulation_starved: z.boolean(),
  level_sensors_suspect: z.boolean(),
  return_held_after_drain: z.boolean(),
  invalidation_pending: z.boolean(),
  supervision: pumpsGuard.shape.supervision.unwrap(),
  refill_pending: z.boolean(),
});

const pumpSettingsGuard = z.object({
  top_off: z.array(z.object({ cron: z.string(), duration_s: z.number() })),
  water_change: z.array(
    z.object({
      cron: z.string(),
      drain_s: z.number(),
      settle_s: z.number(),
      refill_s: z.number(),
    }),
  ),
  flow_lph: z.object({
    makeup: z.number().nullable(),
    drain: z.number().nullable(),
  }),
  resume_window_s: z.number(),
  refill_stop_sensor: z
    .enum([
      "sump_mechanical",
      "sump_biological",
      "sump_pump",
      "main_tank",
      "sump_reserve",
      "sump_return_level",
      "reservoir_ready",
      "reservoir_full",
    ])
    .nullable(),
  min_water_change_gap_h: z.number(),
  reservoir_ready_l: z.number().nullable(),
  sump_buffer_l: z.number().nullable(),
  system_volume_l: z.number().nullable(),
});

export const parseWith = <T>(
  guard: z.ZodType<T>,
  value: unknown,
  what: string,
): T => {
  const result = guard.safeParse(value);

  if (!result.success) {
    const where = result.error.issues
      .map((issue) => issue.path.join("."))
      .filter((path) => path.length > 0)
      .join(", ");

    throw new ApiError(
      "malformed",
      `device ${what} is missing or malformed fields: ${where}`,
      undefined,
      where,
    );
  }

  return result.data;
};

export const assertPumpsStatus = (value: unknown): PumpsStatus =>
  parseWith<PumpsStatus>(pumpsStatusGuard, value, "pump status");

export const assertPumpSettings = (value: unknown): PumpSettings =>
  parseWith<PumpSettings>(pumpSettingsGuard, value, "pump settings");

export const assertChannelStatus = (value: unknown): ChannelStatus =>
  parseWith<ChannelStatus>(channelStatusGuard, value, "pump channel");
