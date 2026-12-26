import type { FloatsMetricsDto, TankTelemetryDto } from "@aquarium/api-client";
import type { Translate, TranslationKey } from "@aquarium/i18n";
import type { CardData } from "./cards";
import { EM_DASH } from "./format";
import type { Metric } from "./semantics";
import { isWaterLevelRole, SENSOR_NAMES } from "./water-level";

const FLOAT_ROLES = ["sump_min", "sump_max", "reservoir_min", "reservoir_max"] as const;
export type FloatRole = (typeof FLOAT_ROLES)[number];

export const FLOAT_NAMES: Record<FloatRole, TranslationKey> = {
  sump_min: "cards.floats.sumpMin",
  sump_max: "cards.floats.sumpMax",
  reservoir_min: "cards.floats.reservoirMin",
  reservoir_max: "cards.floats.reservoirMax",
};

export function isFloatRole(id: string): id is FloatRole {
  return Object.hasOwn(FLOAT_NAMES, id);
}

function sensorName(sensor: string, t: Translate): string {
  return isWaterLevelRole(sensor) ? t(SENSOR_NAMES[sensor]) : sensor;
}

function floatMetric(
  floats: FloatsMetricsDto,
  role: FloatRole,
  t: Translate,
): Metric {
  const label = t(FLOAT_NAMES[role]);
  const state = floats.available ? floats[role] : null;
  if (state === null) return { label, value: EM_DASH };
  return state === "tripped"
    ? { label, value: t("cards.floats.tripped"), state: "error" }
    : { label, value: t("common.ok"), state: "success" };
}

function problem(floats: FloatsMetricsDto, t: Translate): string | null {
  if (!floats.available) return t("cards.floats.unavailable");
  if (floats.power_suspect) return t("cards.floats.powerSuspect");
  const tripped = FLOAT_ROLES.filter((role) => floats[role] === "tripped");
  if (tripped.length > 1) {
    return t("cards.floats.trippedMany", { count: tripped.length });
  }
  const [first] = tripped;
  if (first) return t("cards.floats.trippedOne", { name: t(FLOAT_NAMES[first]) });
  if (floats.suspect_sensors.length > 0) return t("cards.floats.suspect");
  return null;
}

export function floatsCard(
  { floats }: Pick<TankTelemetryDto, "floats">,
  t: Translate,
): CardData | null {
  if (!floats) return null;

  const metrics = FLOAT_ROLES.map((role) => floatMetric(floats, role, t));
  const suspects =
    floats.available && !floats.power_suspect ? floats.suspect_sensors : [];
  if (suspects.length > 0) {
    metrics.push({
      label: t("cards.floats.suspectSensors"),
      value: suspects.map((sensor) => sensorName(sensor, t)).join(", "),
      state: "warning",
    });
  }

  const label = problem(floats, t);
  return {
    title: t("cards.floats.title"),
    status: label ? "degraded" : "ok",
    statusLabel: label ?? t("cards.floats.normal"),
    metrics,
  };
}
