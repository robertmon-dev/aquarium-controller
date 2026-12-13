import { z } from "zod";
import type { DebugStateDto } from "./generated";
import { parseWith } from "./schema";

const group = z.enum([
  "pumps",
  "reservoir",
  "heaters",
  "rgbw",
  "sump_light",
  "co2",
]);

const reason = z.enum([
  "leak",
  "sump_low",
  "return_off",
  "reservoir_empty",
  "tank_overflow",
  "sump_full",
  "sump_high",
  "reservoir_full",
  "ro_valve_closed",
  "levels_unavailable",
  "temperature_unavailable",
  "over_cutoff",
  "ph_low",
  "ph_unavailable",
  "float_sump_min",
  "float_sump_max",
  "float_reservoir_min",
  "float_reservoir_max",
  "system_drained",
]);

const debugStateGuard = z.object({
  interlocks: z.object({
    enabled: z.boolean(),
    blocked: z.array(z.object({ group, id: z.string(), reason })),
  }),
  outputs: z.array(
    z.object({
      group,
      id: z.string(),
      on: z.boolean(),
      duty_percent: z.number().nullable(),
      remaining_s: z.number().nullable(),
      fault: z.string().nullable(),
    }),
  ),
});

export const assertDebugState = (value: unknown): DebugStateDto =>
  parseWith<DebugStateDto>(debugStateGuard, value, "debug state");
