import type { NotificationEntry } from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";

const TRANSLATED_SUBJECTS = ["tank", "sump", "overtime", "leak", "unreadable"] as const;

function subjectLabel(subject: string, t: Translate): string {
  const known = TRANSLATED_SUBJECTS.find((candidate) => candidate === subject);
  return known ? t(`notifications.subjects.${known}`) : subject;
}

export function notificationTitle(entry: NotificationEntry, t: Translate): string {
  const parts = [t(`notifications.events.${entry.kind}`)];
  if (entry.subject) parts.push(subjectLabel(entry.subject, t));
  if (entry.celsius !== null) parts.push(`${entry.celsius.toFixed(1)} °C`);
  return parts.join(" · ");
}

export function notificationTime(entry: NotificationEntry): string {
  return new Date(entry.created_at_epoch_s * 1000).toLocaleString();
}
