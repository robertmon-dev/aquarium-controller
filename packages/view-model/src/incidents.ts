import type { IncidentDto, IncidentKind } from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";
import { formatClock } from "./co2";
import { FLOAT_NAMES, isFloatRole } from "./floats";
import { isWaterLevelRole, SENSOR_NAMES } from "./water-level";
import { resetLabel } from "./watchdog";

export type SeverityFilter = "all" | "critical" | "warning";
export type DiagnosticsTarget = "settings" | "history" | "dashboard" | "debug";

export interface IncidentDay {
  key: string;
  label: string;
  incidents: IncidentDto[];
}

const TRANSLATED_SUBJECTS = [
  "tank",
  "sump",
  "overtime",
  "leak",
  "unreadable",
  "under_reservoir",
  "under_sump",
] as const;

function subjectLabel(subject: string, t: Translate): string {
  const known = TRANSLATED_SUBJECTS.find((candidate) => candidate === subject);
  if (known) return t(`notifications.subjects.${known}`);
  if (isFloatRole(subject)) return t(FLOAT_NAMES[subject]);
  if (isWaterLevelRole(subject)) return t(SENSOR_NAMES[subject]);
  return subject;
}

function restartSubject(subject: string, t: Translate): string {
  const [reason, stalled] = subject.split(":");
  return resetLabel(reason ?? subject, stalled, t);
}

export function incidentTitle(incident: IncidentDto, t: Translate): string {
  const parts = [t(`notifications.incidents.kinds.${incident.kind}`)];
  if (incident.subject) {
    parts.push(
      incident.kind === "controller_restarted"
        ? restartSubject(incident.subject, t)
        : subjectLabel(incident.subject, t),
    );
  }
  if (incident.run_mode === "debug" && incident.kind !== "debug") {
    parts.push(t("notifications.debugTag"));
  }
  return parts.join(" · ");
}

const pad = (value: number) => String(value).padStart(2, "0");

function clockTime(epochS: number): string {
  return formatClock(new Date(epochS * 1000));
}

export function formatLasting(seconds: number): string {
  const minutes = Math.max(0, Math.floor(seconds / 60));
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (minutes === 0) return "<1 min";
  if (hours === 0) return `${rest} min`;
  return rest === 0 ? `${hours} h` : `${hours} h ${rest} min`;
}

function peakPart(incident: IncidentDto, t: Translate): string | null {
  if (incident.peak_celsius === null) return null;
  const label =
    incident.kind === "temperature_low"
      ? t("notifications.incidents.min")
      : t("notifications.incidents.max");
  return `${label} ${incident.peak_celsius.toFixed(1)} °C`;
}

export function activeDetail(
  incident: IncidentDto,
  t: Translate,
): string | null {
  if (
    incident.kind === "telemetry_missing" &&
    incident.last_reading_at_epoch_s !== null
  ) {
    const parts = [
      t("notifications.incidents.lastReading", {
        time: clockTime(incident.last_reading_at_epoch_s),
      }),
    ];
    if (incident.last_celsius !== null) {
      parts.push(
        `${t("notifications.incidents.temp")} ${incident.last_celsius.toFixed(1)} °C`,
      );
    }
    return parts.join(" · ");
  }
  return peakPart(incident, t);
}

export function lastingSince(incident: IncidentDto, nowS: number): string {
  return formatLasting(nowS - incident.started_at_epoch_s);
}

export function historyDetail(incident: IncidentDto, t: Translate): string {
  const start = clockTime(incident.started_at_epoch_s);
  if (incident.ended_at_epoch_s === null) return start;
  if (!incident.end_known)
    return `${start} · ${t("notifications.incidents.endUnknown")}`;
  const range = `${start}–${clockTime(incident.ended_at_epoch_s)}`;
  const tail =
    peakPart(incident, t) ??
    formatLasting(incident.ended_at_epoch_s - incident.started_at_epoch_s);
  return `${range} · ${tail}`;
}

function dayKey(date: Date): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

export function groupByDay(
  history: IncidentDto[],
  now: Date,
  t: Translate,
): IncidentDay[] {
  const today = dayKey(now);
  const yesterday = dayKey(
    new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1),
  );
  const days: IncidentDay[] = [];
  for (const incident of history) {
    const date = new Date(
      (incident.ended_at_epoch_s ?? incident.started_at_epoch_s) * 1000,
    );
    const key = dayKey(date);
    let day = days.find((candidate) => candidate.key === key);
    if (!day) {
      const label =
        key === today
          ? t("notifications.incidents.today")
          : key === yesterday
            ? t("notifications.incidents.yesterday")
            : `${pad(date.getDate())}.${pad(date.getMonth() + 1)}.${date.getFullYear()}`;
      day = { key, label, incidents: [] };
      days.push(day);
    }
    day.incidents.push(incident);
  }
  return days;
}

export function filterBySeverity(
  history: IncidentDto[],
  filter: SeverityFilter,
): IncidentDto[] {
  if (filter === "all") return history;
  return history.filter((incident) => incident.severity === filter);
}

const DIAGNOSTICS: Record<IncidentKind, DiagnosticsTarget> = {
  telemetry_missing: "settings",
  debug: "debug",
  temperature_high: "history",
  temperature_low: "history",
  temperature_probe_lost: "history",
  heater_probe_divergence: "history",
  heater_sensor_fault: "history",
  heater_over_temperature: "history",
  heater_output_fault: "history",
  leak: "dashboard",
  ph_latched: "dashboard",
  circulation_starved: "dashboard",
  return_held: "dashboard",
  level_sensors_suspect: "dashboard",
  expander_unavailable: "dashboard",
  float_tripped: "dashboard",
  floats_power_suspect: "dashboard",
  floats_unavailable: "dashboard",
  float_sensor_mismatch: "dashboard",
  flood_lockout: "dashboard",
  barrel_fault: "dashboard",
  co2_valve_fault: "dashboard",
  storage_fault: "dashboard",
  controller_restarted: "dashboard",
};

export function diagnosticsTarget(kind: IncidentKind): DiagnosticsTarget {
  return DIAGNOSTICS[kind];
}
