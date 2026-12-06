import { z } from "zod";
import { NotificationSaveError } from "./notification-preferences";

const path = "/iron-vox/incidents";
const status = z.enum(["unread", "read", "archived"]);
const kind = z.enum([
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
  "barrel_fault",
  "co2_valve_fault",
  "storage_fault",
  "controller_restarted",
  "debug",
]);
const severity = z.enum(["critical", "warning", "info"]);
const incident = z.object({
  id: z.number(),
  kind,
  subject: z.string().nullable(),
  severity,
  run_mode: z.enum(["normal", "debug"]),
  started_at_epoch_s: z.number(),
  ended_at_epoch_s: z.number().nullable(),
  end_known: z.boolean(),
  peak_celsius: z.number().nullable(),
  last_reading_at_epoch_s: z.number().nullable(),
  last_celsius: z.number().nullable(),
  status,
});
const incidents = z.object({
  unread: z.number(),
  active: incident.array(),
  history: incident.array(),
});

export type IncidentStatus = z.infer<typeof status>;
export type IncidentKind = z.infer<typeof kind>;
export type IncidentSeverity = z.infer<typeof severity>;
export type IncidentDto = z.infer<typeof incident>;
export type IncidentsDto = z.infer<typeof incidents>;

export async function readIncidents(base: string, signal: AbortSignal) {
  const response = await fetch(`${base}${path}`, { signal, cache: "no-store" });
  if (!response.ok) throw new Error("Could not read incidents");
  return incidents.parse(await response.json());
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

export async function setIncidentStatus(
  base: string,
  id: number,
  next: IncidentStatus,
  token: string,
) {
  const response = await write(`${base}${path}/${id}`, token, {
    method: "PATCH",
    body: JSON.stringify({ status: next }),
  });
  return incident.parse(await response.json());
}

export async function readAllIncidents(base: string, token: string): Promise<void> {
  await write(`${base}${path}/read-all`, token, { method: "POST" });
}
