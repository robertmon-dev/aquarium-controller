import {
  ApiError,
  type Co2Fault,
  type Co2MetricsDto,
  type Co2Mode,
  type Co2Reason,
  type Co2StatusDto,
  type Co2Window,
  type PhLatch,
} from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";
import type { CardData } from "./cards";
import { EM_DASH, formatPercent, formatPh } from "./format";
import type { DurationChoice } from "./lighting-request";
import type { Metric, StatusTone } from "./semantics";

export const MAX_CO2_OVERRIDE_S = 14_400;
export const CO2_DEFAULT_OVERRIDE_S = 3_600;

const CO2_WINDOW_REJECTION =
  "the CO2 window must open before it closes in every month";

export const CO2_REASONS: readonly Co2Reason[] = [
  "manual_lock",
  "system_drained",
  "ph_low",
  "leak",
  "snapshot_stale",
  "flood_unavailable",
  "ph_unavailable",
  "pumps_unsupervised",
  "return_off",
  "tank_overflow",
  "circulation_starved",
  "water_moving",
  "manual_off",
  "time_unavailable",
  "outside_window",
];

const CO2_BLOCKERS: readonly Co2Reason[] = [
  "manual_lock",
  "system_drained",
  "ph_low",
  "leak",
  "snapshot_stale",
  "flood_unavailable",
  "ph_unavailable",
  "pumps_unsupervised",
  "return_off",
  "tank_overflow",
  "circulation_starved",
  "water_moving",
];

export type Co2CardState =
  | "open"
  | "closed"
  | "blocked"
  | "latched"
  | "locked"
  | "fault"
  | "unavailable";

export interface Co2View {
  available: boolean;
  open: boolean;
  reason: Co2Reason | null;
  unknownReason: string | null;
  mode: Co2Mode;
  manualLock: boolean;
  lockoutUnsaved: boolean | null;
  phLatched: boolean;
  latch: PhLatch | null;
  window: Co2Window | null;
  fault: Co2Fault | null;
  overrideExpiresInS: number | null;
  ph: number | null;
  electrodeHealth: number | null;
}

export interface Co2Failure {
  title: string;
  message: string;
}

export interface Co2Permissions {
  canForceOn: boolean;
  canForceOff: boolean;
  canResume: boolean;
  canToggleLock: boolean;
  canClearLatch: boolean;
}

const TONES: Record<Co2CardState, StatusTone> = {
  open: "ok",
  closed: "ok",
  blocked: "degraded",
  latched: "degraded",
  locked: "degraded",
  fault: "degraded",
  unavailable: "off",
};

export function isCo2Reason(value: string | null | undefined): value is Co2Reason {
  return (
    typeof value === "string" &&
    (CO2_REASONS as readonly string[]).includes(value)
  );
}

export function isCo2Blocker(reason: Co2Reason | null): boolean {
  return reason !== null && CO2_BLOCKERS.includes(reason);
}

export function co2ReasonLabel(reason: Co2Reason, t: Translate): string {
  return t(`co2.reasons.${reason}`);
}

export function co2View(
  metrics: Co2MetricsDto,
  status: Co2StatusDto | null,
): Co2View {
  const mode = metrics.mode ?? "auto";
  const phLatched = metrics.ph_latched ?? false;
  const rawReason: string | null = metrics.reason ?? null;
  const reason = isCo2Reason(rawReason) ? rawReason : null;

  return {
    available: metrics.available === true,
    open: metrics.solenoid_open,
    reason,
    unknownReason: reason === null ? rawReason : null,
    mode,
    manualLock: metrics.manual_lock ?? false,
    lockoutUnsaved: metrics.lockout_unsaved ?? null,
    phLatched,
    latch: phLatched ? (status?.ph_latch ?? null) : null,
    window: status?.window ?? null,
    fault: metrics.fault ?? null,
    overrideExpiresInS:
      mode === "auto" ? null : (status?.override_expires_in_s ?? null),
    ph: metrics.current_ph,
    electrodeHealth: metrics.ph_electrode_health,
  };
}

export function co2LockoutNotice(
  view: Co2View,
  t: Translate,
): { variant: "info" | "warning"; message: string } | null {
  if (!view.manualLock && !view.phLatched) return null;
  if (view.lockoutUnsaved === null) {
    return { variant: "info", message: t("co2.lockoutPersistenceUnknown") };
  }
  if (view.lockoutUnsaved) {
    return { variant: "warning", message: t("co2.lockedUnsavedBody") };
  }
  return view.manualLock
    ? { variant: "info", message: t("co2.lockedBody") }
    : null;
}

export function co2MetricsSignature(metrics: Co2MetricsDto): string {
  return [
    metrics.available === true,
    metrics.solenoid_open,
    metrics.reason ?? null,
    metrics.mode ?? "auto",
    metrics.manual_lock ?? false,
    metrics.ph_latched ?? false,
    metrics.lockout_unsaved ?? null,
    metrics.fault ?? null,
  ].join("|");
}

export function co2CardState(view: Co2View): Co2CardState {
  if (!view.available) return "unavailable";
  if (view.fault !== null) return "fault";
  if (view.phLatched) return "latched";
  if (view.manualLock) return "locked";
  if (view.open) return "open";
  if (view.unknownReason !== null) return "blocked";
  return isCo2Blocker(view.reason) ? "blocked" : "closed";
}

export function formatMinuteOfDay(minute: number): string {
  const hours = String(Math.floor(minute / 60)).padStart(2, "0");
  const minutes = String(minute % 60).padStart(2, "0");
  return `${hours}:${minutes}`;
}

export function formatCo2Window(window: Co2Window | null): string {
  if (window === null) return EM_DASH;
  return `${formatMinuteOfDay(window.opens_at_min)}–${formatMinuteOfDay(
    window.closes_at_min,
  )}`;
}

export function formatClock(date: Date): string {
  return formatMinuteOfDay(date.getHours() * 60 + date.getMinutes());
}

export function latchMessage(latch: PhLatch | null, t: Translate): string {
  if (latch === null) return t("co2.latchBodyUnknown");

  const ph = formatPh(latch.ph);

  if (latch.tripped_at_epoch_s === null) {
    return t("co2.latchBodyNoTime", { ph });
  }

  const time = formatClock(new Date(latch.tripped_at_epoch_s * 1000));
  return t("co2.latchBody", { ph, time });
}

function co2ReasonValue(view: Co2View, t: Translate): string {
  if (!view.available) return EM_DASH;
  if (view.reason !== null) return co2ReasonLabel(view.reason, t);
  if (view.unknownReason !== null) {
    return t("co2.reasons.unknown", { reason: view.unknownReason });
  }
  return EM_DASH;
}

export function co2CardData(view: Co2View, t: Translate): CardData {
  const state = co2CardState(view);
  const known = view.available;

  return {
    title: t("co2.title"),
    status: TONES[state],
    statusLabel: t(`co2.states.${state}`),
    metrics: [
      phMetric(view, t),
      {
        label: t("co2.valve"),
        value: known
          ? view.open
            ? t("co2.valveOpen")
            : t("co2.valveClosed")
          : EM_DASH,
      },
      { label: t("co2.reason"), value: co2ReasonValue(view, t) },
      {
        label: t("co2.mode"),
        value: known ? t(`co2.modes.${view.mode}`) : EM_DASH,
      },
      {
        label: t("co2.window"),
        value: known ? formatCo2Window(view.window) : EM_DASH,
      },
      electrodeMetric(view, t),
    ],
  };
}

function phMetric(view: Co2View, t: Translate): Metric {
  return { label: t("co2.ph"), value: formatPh(view.ph) };
}

function electrodeMetric(view: Co2View, t: Translate): Metric {
  return {
    label: t("co2.electrode"),
    value:
      view.electrodeHealth === null
        ? EM_DASH
        : formatPercent(Math.round(view.electrodeHealth * 100)),
  };
}

export function co2Readings(view: Co2View, t: Translate): Metric[] {
  return [phMetric(view, t), electrodeMetric(view, t)];
}

export function co2Permissions(view: Co2View, busy: boolean): Co2Permissions {
  const ready = view.available && !busy;

  return {
    canForceOn: ready && !isCo2Blocker(view.reason),
    canForceOff: ready,
    canResume: ready && view.mode !== "auto",
    canToggleLock: ready,
    canClearLatch: ready && view.phLatched,
  };
}

export function co2OverrideDurations(t: Translate): DurationChoice[] {
  return [
    { label: t("durations.m15"), seconds: 900 },
    { label: t("durations.h1"), seconds: 3_600 },
    { label: t("durations.h4"), seconds: MAX_CO2_OVERRIDE_S },
  ];
}

export function describeCo2Failure(error: unknown, t: Translate): string {
  if (!(error instanceof ApiError)) {
    return error instanceof Error ? error.message : String(error);
  }

  if (error.kind === "unauthorized") return t("deviceForm.tokenRejected");
  if (error.kind === "transport") return t("co2.unreachableBody");
  if (error.kind === "malformed") return t("co2.unreadableBody");

  if (error.status === 409 && isCo2Reason(error.detail)) {
    return t("co2.blockedBy", { reason: co2ReasonLabel(error.detail, t) });
  }

  if (error.status === 500) return t("co2.notStored");

  const detail = error.detail?.trim();

  if (error.status === 400 && detail === CO2_WINDOW_REJECTION) {
    return t("co2.validation.windowOrder");
  }

  return detail !== undefined && detail !== "" ? detail : error.message;
}

function co2FailureTitle(
  error: unknown,
  t: Translate,
  refusedTitle: string,
): string {
  if (!(error instanceof ApiError)) return refusedTitle;
  if (error.kind === "transport") return t("co2.unreachable");
  if (error.kind === "malformed") return t("co2.unreadable");
  return refusedTitle;
}

export function co2Failure(
  error: unknown,
  t: Translate,
  refusedTitle: string = t("co2.refused"),
): Co2Failure {
  return {
    title: co2FailureTitle(error, t, refusedTitle),
    message: describeCo2Failure(error, t),
  };
}
