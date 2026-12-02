import { z } from "zod";

const path = "/iron-vox/settings/notifications";
const preference = z.object({
  kind: z.enum(["telemetry_missing", "telemetry_restored"]),
  channel: z.enum(["email", "sms", "mobile_push", "web_push"]),
  enabled: z.boolean(),
});

export type NotificationPreferenceDto = z.infer<typeof preference>;

export async function readNotificationPreferences(signal: AbortSignal) {
  const response = await fetch(path, { signal, cache: "no-store" });
  if (!response.ok) throw new Error("Could not read notification preferences");
  return preference.array().parse(await response.json());
}

export async function setNotificationPreference(change: NotificationPreferenceDto, token: string) {
  const response = await fetch(path, {
    method: "PATCH",
    redirect: "error",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token}`,
    },
    body: JSON.stringify(change),
  });
  if (!response.ok) throw new NotificationSaveError(response.status);
  return preference.parse(await response.json());
}

export class NotificationSaveError extends Error {
  constructor(readonly status: number) {
    super(`Notification preferences returned HTTP ${status}`);
  }
}
