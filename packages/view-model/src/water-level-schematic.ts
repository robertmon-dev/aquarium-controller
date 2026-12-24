import type {
  WaterLevelEntryDto,
  WaterLevelMetricsDto,
  WaterLevelRole,
} from "@aquarium/api-client";
import type { Translate, TranslationKey } from "@aquarium/i18n";
import type { StatusTone } from "./semantics";

export type SensorState = "wet" | "dry" | "faulty" | "unknown";

export type ChamberId =
  | "main_tank"
  | "sump_mechanical"
  | "sump_biological"
  | "sump_return"
  | "reservoir";

export type ChamberFill = number | "unknown" | null;

export interface SchematicSensor {
  role: WaterLevelRole;
  label: string;
  state: SensorState;
  stateLabel: string | null;
}

export interface SchematicChamber {
  id: ChamberId;
  sensors: SchematicSensor[];
  fill: ChamberFill;
}

export interface WaterLevelSchematicData {
  title: string;
  status: StatusTone;
  statusLabel: string;
  available: boolean;
  chambers: Record<ChamberId, SchematicChamber>;
}

const CHAMBERS: Record<ChamberId, [WaterLevelRole, TranslationKey][]> = {
  main_tank: [["main_tank", "water.schematic.overflow"]],
  sump_mechanical: [["sump_mechanical", "water.schematic.mechanical"]],
  sump_biological: [["sump_biological", "water.schematic.biological"]],
  sump_return: [
    ["sump_pump", "water.schematic.low"],
    ["sump_return_level", "water.schematic.operating"],
  ],
  reservoir: [
    ["sump_reserve", "water.schematic.bottom"],
    ["reservoir_ready", "water.schematic.waterChange"],
    ["reservoir_full", "water.schematic.full"],
  ],
};

const STATE_LABELS: Record<Exclude<SensorState, "unknown">, TranslationKey> = {
  wet: "water.schematic.wet",
  dry: "water.schematic.dry",
  faulty: "water.schematic.faulty",
};

function sensorState(entry: WaterLevelEntryDto, available: boolean): SensorState {
  if (!available) return "unknown";
  if (entry.faulty) return "faulty";
  return entry.wet ? "wet" : "dry";
}

function chamberFill(sensors: SchematicSensor[]): ChamberFill {
  if (sensors.some((s) => s.state === "faulty" || s.state === "unknown")) return "unknown";
  let highest: number | null = null;
  for (const [index, sensor] of sensors.entries()) {
    if (sensor.state === "wet") highest = index;
  }
  return highest;
}

function cardStatus(
  levels: WaterLevelMetricsDto,
  faulty: number,
  t: Translate,
): Pick<WaterLevelSchematicData, "status" | "statusLabel"> {
  if (levels.available === false) {
    const expander = levels.expander?.state;
    if (expander === "unreachable")
      return { status: "degraded", statusLabel: t("water.schematic.expanderUnreachable") };
    if (expander === "rejected")
      return { status: "degraded", statusLabel: t("water.schematic.expanderRejected") };
    return { status: "off", statusLabel: t("common.noData") };
  }
  if (faulty === 1) return { status: "degraded", statusLabel: t("water.faultyOne") };
  if (faulty > 1)
    return { status: "degraded", statusLabel: t("water.faultyMany", { count: faulty }) };
  return levels.sensors_healthy
    ? { status: "ok", statusLabel: t("common.healthy") }
    : { status: "off", statusLabel: t("common.sensorsOff") };
}

export function waterLevelSchematic(
  levels: WaterLevelMetricsDto,
  t: Translate,
): WaterLevelSchematicData {
  const available = levels.available !== false;
  let faulty = 0;

  const chambers = Object.fromEntries(
    (Object.entries(CHAMBERS) as [ChamberId, [WaterLevelRole, TranslationKey][]][]).map(
      ([id, roles]) => {
        const sensors = roles.map(([role, key]): SchematicSensor => {
          const state = sensorState(levels[role], available);
          if (state === "faulty") faulty += 1;
          return {
            role,
            label: t(key),
            state,
            stateLabel: state === "unknown" ? null : t(STATE_LABELS[state]),
          };
        });
        return [id, { id, sensors, fill: chamberFill(sensors) }];
      },
    ),
  ) as Record<ChamberId, SchematicChamber>;

  return {
    title: t("water.title"),
    available,
    chambers,
    ...cardStatus(levels, faulty, t),
  };
}
