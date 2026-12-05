import type {
  WaterLevelEntryDto,
  WaterLevelMetricsDto,
  WaterLevelRole,
} from "@aquarium/api-client";
import type { Translate, TranslationKey } from "@aquarium/i18n";
import type { ChipVariant, StatusTone } from "./semantics";

export interface WaterLevelChip {
  label: string;
  variant: ChipVariant;
}

export interface WaterLevelCardData {
  title: string;
  status: StatusTone;
  statusLabel: string;
  chips: WaterLevelChip[];
}

export const SENSOR_NAMES: Record<WaterLevelRole, TranslationKey> = {
  main_tank: "water.mainTank",
  sump_mechanical: "water.mechanical",
  sump_biological: "water.biological",
  sump_pump: "water.pump",
  sump_return_level: "water.returnChamber",
  sump_reserve: "water.reserve",
  reservoir_ready: "water.reservoirReady",
  reservoir_full: "water.reservoirFull",
};

export function isWaterLevelRole(id: string): id is WaterLevelRole {
  return Object.hasOwn(SENSOR_NAMES, id);
}

const SENSORS = (Object.entries(SENSOR_NAMES) as [WaterLevelRole, TranslationKey][]).map(
  ([role, key]): [TranslationKey, WaterLevelRole] => [key, role],
);

function variantOf(entry: WaterLevelEntryDto): ChipVariant {
  if (entry.faulty) return "faulty";
  return entry.wet ? "wet" : "dry";
}

export function waterLevelCard(
  levels: WaterLevelMetricsDto,
  t: Translate,
): WaterLevelCardData {
  if (levels.available === false) {
    return {
      title: t("water.title"),
      status: "off",
      statusLabel: t("common.noData"),
      chips: SENSORS.map(([key]) => ({ label: t(key), variant: "default" })),
    };
  }

  const chips = SENSORS.map(([key, field]) => ({
    label: t(key),
    variant: variantOf(levels[field] as WaterLevelEntryDto),
  }));

  const faulty = chips.filter((chip) => chip.variant === "faulty").length;

  if (faulty > 0) {
    return {
      title: t("water.title"),
      status: "degraded",
      statusLabel:
        faulty === 1
          ? t("water.faultyOne")
          : t("water.faultyMany", { count: faulty }),
      chips,
    };
  }

  return {
    title: t("water.title"),
    status: levels.sensors_healthy ? "ok" : "off",
    statusLabel: levels.sensors_healthy
      ? t("common.healthy")
      : t("common.sensorsOff"),
    chips,
  };
}
