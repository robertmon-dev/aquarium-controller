import type { NotificationEntry } from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";

export function notificationTitle(entry: NotificationEntry, t: Translate): string {
  const title = t(`notifications.events.${entry.kind}`);
  return entry.celsius === null ? title : `${title} · ${entry.celsius.toFixed(1)} °C`;
}

export function notificationTime(entry: NotificationEntry): string {
  return new Date(entry.created_at_epoch_s * 1000).toLocaleString();
}
