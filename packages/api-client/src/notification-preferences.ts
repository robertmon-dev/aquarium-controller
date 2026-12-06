import { z } from "zod";

const path = "/iron-vox/settings/notifications";
const preference = z.object({
  kind: z.enum([
    "telemetry_missing",
    "telemetry_restored",
    "leak",
    "temperature",
    "ph_latch",
    "heaters",
    "water",
    "automation",
    "storage",
    "restarts",
    "debug",
  ]),
  channel: z.enum(["email", "sms", "mobile_push", "web_push"]),
  enabled: z.boolean(),
});
const row = preference.extend({ available: z.boolean() });

export type NotificationPreferenceDto = z.infer<typeof preference>;
export type NotificationPreferenceRow = z.infer<typeof row>;

export async function readNotificationPreferences(base: string, signal: AbortSignal) {
  const response = await fetch(`${base}${path}`, { signal, cache: "no-store" });
  if (!response.ok) throw new Error("Could not read notification preferences");
  return row.array().parse(await response.json());
}

export async function setNotificationPreference(
  base: string,
  { kind, channel, enabled }: NotificationPreferenceDto,
  token: string,
) {
  const response = await fetch(`${base}${path}`, {
    method: "PATCH",
    redirect: "error",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token}`,
    },
    body: JSON.stringify({ kind, channel, enabled }),
  });
  if (!response.ok) throw new NotificationSaveError(response.status);
  return preference.parse(await response.json());
}

export class NotificationSaveError extends Error {
  constructor(readonly status: number) {
    super(`Notification preferences returned HTTP ${status}`);
  }
}
