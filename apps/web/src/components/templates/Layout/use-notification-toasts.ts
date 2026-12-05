import type { NotificationEntry, NotificationInboxDto } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { notificationTitle } from "@aquarium/view-model";
import { useEffect, useRef } from "react";
import { toast, type TypeOptions } from "react-toastify";

const TONES: Record<NotificationEntry["kind"], TypeOptions> = {
  telemetry_missing: "warning",
  telemetry_restored: "success",
  leak_detected: "error",
  leak_cleared: "success",
  temperature_high: "warning",
  temperature_low: "warning",
  temperature_normal: "success",
  ph_latched: "warning",
  heater_probe_divergence: "error",
  heater_sensor_fault: "warning",
  heater_over_temperature: "error",
  heater_output_fault: "error",
  heater_recovered: "success",
  circulation_starved: "error",
  return_held: "warning",
  level_sensors_suspect: "warning",
  expander_unavailable: "warning",
  float_tripped: "error",
  floats_power_suspect: "error",
  floats_unavailable: "warning",
  float_sensor_mismatch: "warning",
  barrel_fault: "warning",
  co2_valve_fault: "error",
  storage_fault: "warning",
  debug_entered: "warning",
  debug_left: "info",
  debug_reminder: "warning",
};

export function useNotificationToasts(inbox: NotificationInboxDto | undefined) {
  const t = useT();
  const newestSeen = useRef<number | null>(null);

  useEffect(() => {
    if (!inbox) return;
    const seen = newestSeen.current;
    newestSeen.current = Math.max(seen ?? 0, ...inbox.items.map((entry) => entry.id));
    if (seen === null) return;
    inbox.items
      .filter((entry) => entry.id > seen && entry.status === "unread")
      .reverse()
      .forEach((entry) => {
        toast(notificationTitle(entry, t), {
          type: TONES[entry.kind],
          toastId: `notification-${entry.id}`,
          ...(entry.kind === "leak_detected" ? { autoClose: false as const } : {}),
        });
      });
  }, [inbox, t]);
}
