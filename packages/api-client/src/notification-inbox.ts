import { z } from "zod";
import { NotificationSaveError } from "./notification-preferences";

const path = "/iron-vox/notifications";
const status = z.enum(["unread", "read", "archived"]);
const entry = z.object({
  id: z.number(),
  created_at_epoch_s: z.number(),
  kind: z.enum([
    "telemetry_missing",
    "telemetry_restored",
    "leak_detected",
    "leak_cleared",
    "temperature_high",
    "temperature_low",
    "temperature_normal",
    "ph_latched",
    "heater_probe_divergence",
    "heater_sensor_fault",
    "heater_over_temperature",
    "heater_output_fault",
    "heater_recovered",
    "circulation_starved",
    "return_held",
    "level_sensors_suspect",
    "expander_unavailable",
    "float_tripped",
    "floats_power_suspect",
    "floats_unavailable",
    "float_sensor_mismatch",
    "barrel_fault",
    "co2_valve_fault",
    "storage_fault",
    "debug_entered",
    "debug_left",
    "debug_reminder",
  ]),
  celsius: z.number().nullable(),
  subject: z.string().nullable().default(null),
  run_mode: z.enum(["normal", "debug"]).default("normal"),
  status,
});
const inbox = z.object({ unread: z.number(), items: entry.array() });

export type NotificationStatus = z.infer<typeof status>;
export type NotificationEntry = z.infer<typeof entry>;
export type NotificationInboxDto = z.infer<typeof inbox>;

export async function readNotificationInbox(base: string, signal: AbortSignal) {
  const response = await fetch(`${base}${path}`, { signal, cache: "no-store" });
  if (!response.ok) throw new Error("Could not read notifications");
  return inbox.parse(await response.json());
}

async function write(url: string, token: string, init: { method: string; body?: string }) {
  const response = await fetch(url, {
    ...init,
    redirect: "error",
    headers: { "Content-Type": "application/json", Authorization: `Bearer ${token}` },
  });
  if (!response.ok) throw new NotificationSaveError(response.status);
  return response;
}

export async function setNotificationStatus(
  base: string,
  id: number,
  next: NotificationStatus,
  token: string,
) {
  const response = await write(`${base}${path}/${id}`, token, {
    method: "PATCH",
    body: JSON.stringify({ status: next }),
  });
  return entry.parse(await response.json());
}

export async function readAllNotifications(base: string, token: string): Promise<void> {
  await write(`${base}${path}/read-all`, token, { method: "POST" });
}
