import { z } from "zod";
import type { Co2Settings, Co2StatusDto } from "./generated";
import {
  co2FaultGuard,
  co2ModeGuard,
  co2ReasonGuard,
  parseWith,
} from "./schema";

const co2StatusGuard = z.object({
  open: z.boolean(),
  reason: co2ReasonGuard.nullable(),
  mode: co2ModeGuard,
  override_expires_in_s: z.number().nullable(),
  manual_lock: z.boolean(),
  ph_latch: z
    .object({
      tripped_at_epoch_s: z.number().nullable(),
      ph: z.number(),
    })
    .nullable(),
  lockout_unsaved: z.boolean().exactOptional(),
  window: z
    .object({
      opens_at_min: z.number(),
      closes_at_min: z.number(),
    })
    .nullable(),
  fault: co2FaultGuard.nullable(),
});

const co2SettingsGuard = z.object({
  open_before_sunrise_min: z.number(),
  close_before_sunset_min: z.number(),
  ph_floor: z.number(),
  ph_trip_s: z.number(),
});

export const assertCo2Status = (value: unknown): Co2StatusDto =>
  parseWith<Co2StatusDto>(co2StatusGuard, value, "co2 status");

export const assertCo2Settings = (value: unknown): Co2Settings =>
  parseWith<Co2Settings>(co2SettingsGuard, value, "co2 settings");
