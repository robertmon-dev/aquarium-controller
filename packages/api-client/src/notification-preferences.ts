import { z } from "zod";
import { MissingIronVoxTokenError, signedStackWrite } from "./stack-writes";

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
  ironVoxToken: string | undefined,
) {
  const response = await signedStackWrite(
    base,
    ironVoxToken,
    "PATCH",
    path,
    JSON.stringify({ kind, channel, enabled }),
  );
  if (!response.ok) throw await NotificationSaveError.from(response);
  return preference.parse(await response.json());
}

export class NotificationSaveError extends Error {
  constructor(
    readonly status: number,
    readonly reason = "",
  ) {
    super(`Iron Vox returned HTTP ${status}`);
    this.name = "NotificationSaveError";
  }

  static async from(response: Response): Promise<NotificationSaveError> {
    const reason =
      response.status === 401
        ? (await response.text().catch(() => "")).trim()
        : "";
    return new NotificationSaveError(response.status, reason);
  }
}

export type NotificationFailure = "missingToken" | "rejected" | "failed";

export function notificationFailure(error: unknown): NotificationFailure {
  if (error instanceof MissingIronVoxTokenError) return "missingToken";
  return error instanceof NotificationSaveError &&
    error.status === 401 &&
    error.reason !== "stale"
    ? "rejected"
    : "failed";
}
