import type {
  FloatsMetricsDto,
  FloodStatus,
  WaterLevelEntryDto,
  WaterLevelMetricsDto,
  WaterLevelRole,
} from "@aquarium/api-client";
import type { Translate, TranslationKey } from "@aquarium/i18n";
import type { FloatRole } from "./floats";
import type { StatusTone } from "./semantics";

export type SensorState = "wet" | "dry" | "faulty" | "unknown";

export type ChamberId =
  | "main_tank"
  | "sump_mechanical"
  | "sump_biological"
  | "sump_return"
  | "reservoir";

export type FloatMarkerState = "ok" | "tripped" | "unknown";

export type LevelPoint = WaterLevelRole | FloatRole;

export type ChamberFill = LevelPoint | "unknown" | null;

export interface SchematicSensor {
  role: WaterLevelRole;
  label: string;
  state: SensorState;
  stateLabel: string | null;
}

export interface SchematicFloat {
  role: FloatRole;
  label: string;
  state: FloatMarkerState;
  stateLabel: string | null;
}

export type ProbeZone = "sump" | "reservoir";

export type SchematicProbeState = "dry" | "flooded" | "unknown";

export interface SchematicProbe {
  zone: ProbeZone;
  label: string;
  state: SchematicProbeState;
  stateLabel: string | null;
}

export interface SchematicChamber {
  id: ChamberId;
  sensors: SchematicSensor[];
  floats: SchematicFloat[];
  fill: ChamberFill;
}

export interface WaterLevelSchematicData {
  title: string;
  status: StatusTone;
  statusLabel: string;
  available: boolean;
  chambers: Record<ChamberId, SchematicChamber>;
  probes: SchematicProbe[];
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

const CHAMBER_FLOATS: Record<ChamberId, [FloatRole, TranslationKey][]> = {
  main_tank: [],
  sump_mechanical: [],
  sump_biological: [],
  sump_return: [
    ["sump_min", "water.schematic.floatMin"],
    ["sump_max", "water.schematic.floatMax"],
  ],
  reservoir: [
    ["reservoir_min", "water.schematic.floatMin"],
    ["reservoir_max", "water.schematic.floatMax"],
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

function floatPosition(role: FloatRole, state: Exclude<FloatMarkerState, "unknown">): TranslationKey {
  const lifted = role.endsWith("_min") ? state === "ok" : state === "tripped";
  return lifted ? "water.schematic.floatUp" : "water.schematic.floatDown";
}

function floatState(floats: FloatsMetricsDto, role: FloatRole): FloatMarkerState {
  if (!floats.available || floats.power_suspect) return "unknown";
  return floats[role] ?? "unknown";
}

function chamberFloats(
  id: ChamberId,
  floats: FloatsMetricsDto | undefined,
  t: Translate,
): SchematicFloat[] {
  if (!floats) return [];
  return CHAMBER_FLOATS[id].map(([role, key]) => {
    const state = floatState(floats, role);
    return {
      role,
      label: t(key),
      state,
      stateLabel: state === "unknown" ? null : t(floatPosition(role, state)),
    };
  });
}

function chamberFill(sensors: SchematicSensor[], floats: SchematicFloat[]): ChamberFill {
  if (sensors.some((s) => s.state === "faulty" || s.state === "unknown")) return "unknown";
  const [min, max] = floats;
  if (max?.state === "tripped") return max.role;
  let highest: LevelPoint | null = min?.state === "ok" ? min.role : null;
  for (const sensor of sensors) {
    if (sensor.state === "wet") highest = sensor.role;
  }
  return highest;
}

const PROBE_ZONES: ProbeZone[] = ["sump", "reservoir"];

function schematicProbes(flood: FloodStatus | undefined, t: Translate): SchematicProbe[] {
  if (!flood) return [];
  return PROBE_ZONES.map((zone) => {
    const label = t("water.schematic.floodProbe");
    if (!flood.probes) return { zone, label, state: "unknown", stateLabel: null };
    return flood.probes[zone]
      ? { zone, label, state: "flooded", stateLabel: t("cards.flood.wet") }
      : { zone, label, state: "dry", stateLabel: t("cards.flood.dry") };
  });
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
  floats: FloatsMetricsDto | undefined,
  flood: FloodStatus | undefined,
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
        const chamberFloatList = chamberFloats(id, floats, t);
        return [
          id,
          { id, sensors, floats: chamberFloatList, fill: chamberFill(sensors, chamberFloatList) },
        ];
      },
    ),
  ) as Record<ChamberId, SchematicChamber>;

  return {
    title: t("water.title"),
    available,
    chambers,
    probes: schematicProbes(flood, t),
    ...cardStatus(levels, faulty, t),
  };
}
