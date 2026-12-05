import type { NotificationEntry } from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";
import { FLOAT_NAMES, isFloatRole } from "./floats";
import { isWaterLevelRole, SENSOR_NAMES } from "./water-level";

const TRANSLATED_SUBJECTS = ["tank", "sump", "overtime", "leak", "unreadable"] as const;

function subjectLabel(subject: string, t: Translate): string {
  const known = TRANSLATED_SUBJECTS.find((candidate) => candidate === subject);
  if (known) return t(`notifications.subjects.${known}`);
  if (isFloatRole(subject)) return t(FLOAT_NAMES[subject]);
  if (isWaterLevelRole(subject)) return t(SENSOR_NAMES[subject]);
  return subject;
}

const DEBUG_EVENTS = ["debug_entered", "debug_left", "debug_reminder"] as const;

function lasted(minutes: number): string {
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) return `${rest} min`;
  return rest === 0 ? `${hours} h` : `${hours} h ${rest} min`;
}

function subjectPart(entry: NotificationEntry, t: Translate): string | null {
  if (!entry.subject) return null;
  if (entry.kind === "debug_reminder") {
    const minutes = Number(entry.subject);
    return Number.isFinite(minutes) ? lasted(minutes) : null;
  }
  return subjectLabel(entry.subject, t);
}

export function notificationTitle(entry: NotificationEntry, t: Translate): string {
  const parts = [t(`notifications.events.${entry.kind}`)];
  const subject = subjectPart(entry, t);
  if (subject) parts.push(subject);
  if (entry.celsius !== null) parts.push(`${entry.celsius.toFixed(1)} °C`);
  const debugEvent = DEBUG_EVENTS.some((kind) => kind === entry.kind);
  if (entry.run_mode === "debug" && !debugEvent) parts.push(t("notifications.debugTag"));
  return parts.join(" · ");
}

export function notificationTime(entry: NotificationEntry): string {
  return new Date(entry.created_at_epoch_s * 1000).toLocaleString();
}
