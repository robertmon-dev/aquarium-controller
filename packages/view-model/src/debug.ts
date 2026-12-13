import {
  ApiError,
  type DebugBlocker,
  type DebugGroup,
  type DebugOutputDto,
  type DebugStateDto,
  type DebugSwitchTarget,
  type HeaterId,
  type PumpId,
  type ReservoirChannel,
  type RgbwId,
  type TankTelemetryDto,
} from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";

type OutputId =
  PumpId | ReservoirChannel | HeaterId | RgbwId | "light" | "valve";

export type DebugControlState = "on" | "off" | "blocked" | "fault";

export interface DebugRow {
  group: DebugGroup;
  id: string;
  label: string;
  on: boolean;
  dutyPercent: number | null;
  remainingS: number | null;
  state: DebugControlState;
  reason: string | null;
}

export interface DebugSection {
  group: DebugGroup;
  title: string;
  rows: DebugRow[];
}

export const DEBUG_GROUPS: readonly DebugGroup[] = [
  "pumps",
  "reservoir",
  "heaters",
  "rgbw",
  "sump_light",
  "co2",
];

const OUTPUT_ID_SET: Record<OutputId, true> = {
  return: true,
  uv: true,
  makeup: true,
  drain: true,
  ro_valve: true,
  booster: true,
  tap_valve: true,
  mixer: true,
  tank: true,
  sump: true,
  red: true,
  green: true,
  blue: true,
  white: true,
  light: true,
  valve: true,
};

const BLOCKER_SET: Record<DebugBlocker, true> = {
  leak: true,
  sump_low: true,
  return_off: true,
  reservoir_empty: true,
  tank_overflow: true,
  sump_full: true,
  sump_high: true,
  reservoir_full: true,
  ro_valve_closed: true,
  levels_unavailable: true,
  temperature_unavailable: true,
  over_cutoff: true,
  ph_low: true,
  ph_unavailable: true,
  float_sump_min: true,
  float_sump_max: true,
  float_reservoir_min: true,
  float_reservoir_max: true,
  system_drained: true,
};

const RGBW_SET: Record<RgbwId, true> = {
  red: true,
  green: true,
  blue: true,
  white: true,
};

export const DEBUG_BLOCKERS = Object.keys(BLOCKER_SET) as DebugBlocker[];

const RGBW_IDS = Object.keys(RGBW_SET) as RgbwId[];

const isOutputId = (id: string): id is OutputId => id in OUTPUT_ID_SET;

const isBlocker = (value: string | undefined): value is DebugBlocker =>
  value !== undefined && value in BLOCKER_SET;

export function isDebugMode(
  snapshot: Pick<TankTelemetryDto, "run_mode"> | undefined,
): boolean {
  return snapshot?.run_mode === "debug";
}

export type RunModeState = "pending" | "normal" | "debug";

export function runModeState({
  connected,
  snapshot,
  pending,
}: {
  connected: boolean;
  snapshot: Pick<TankTelemetryDto, "run_mode"> | undefined;
  pending: boolean;
}): RunModeState {
  if (!connected) return "normal";
  if (snapshot) return isDebugMode(snapshot) ? "debug" : "normal";
  return pending ? "pending" : "normal";
}

export function blockerLabel(reason: DebugBlocker, t: Translate): string {
  return t(`debug.reasons.${reason}`);
}

function outputLabel(id: string, t: Translate): string {
  return isOutputId(id) ? t(`debug.outputs.${id}`) : id;
}

function controlState(
  output: DebugOutputDto,
  blocked: DebugBlocker | undefined,
): DebugControlState {
  if (output.fault !== null) return "fault";
  if (output.on) return "on";
  return blocked ? "blocked" : "off";
}

function rowReason(
  state: DebugControlState,
  output: DebugOutputDto,
  blocked: DebugBlocker | undefined,
  t: Translate,
): string | null {
  if (state === "fault") return `${t("debug.fault")}: ${output.fault}`;
  if (state === "blocked" && blocked) return blockerLabel(blocked, t);
  return null;
}

export function debugSections(
  state: DebugStateDto,
  t: Translate,
): DebugSection[] {
  const blocked = new Map(
    state.interlocks.blocked.map((b) => [`${b.group}/${b.id}`, b.reason]),
  );

  return DEBUG_GROUPS.map((group) => ({
    group,
    title: t(`debug.groups.${group}`),
    rows: state.outputs
      .filter((output) => output.group === group)
      .map((output) => {
        const reason = blocked.get(`${output.group}/${output.id}`);
        const control = controlState(output, reason);

        return {
          group: output.group,
          id: output.id,
          label: outputLabel(output.id, t),
          on: output.on,
          dutyPercent: output.duty_percent,
          remainingS: output.remaining_s,
          state: control,
          reason: rowReason(control, output, reason, t),
        };
      }),
  })).filter((section) => section.rows.length > 0);
}

export function sectionActive(section: DebugSection): boolean {
  return section.rows.some((row) => row.on);
}

export function canSwitch(row: DebugRow): boolean {
  return row.on || row.state !== "blocked";
}

export function switchTarget(
  group: DebugGroup,
  id: string,
): DebugSwitchTarget | null {
  switch (group) {
    case "pumps":
      return { group, id: id as PumpId };
    case "reservoir":
      return { group, id: id as ReservoirChannel };
    case "heaters":
      return { group, id: id as HeaterId };
    case "sump_light":
      return { group, id: "light" };
    case "co2":
      return { group, id: "valve" };
    case "rgbw":
      return null;
  }
}

export function rgbwChannel(id: string): RgbwId | null {
  return RGBW_IDS.find((channel) => channel === id) ?? null;
}

export function describeDebugFailure(error: Error, t: Translate): string {
  if (
    error instanceof ApiError &&
    error.status === 409 &&
    isBlocker(error.detail)
  ) {
    return blockerLabel(error.detail, t);
  }
  if (error instanceof ApiError && error.detail) {
    return `${error.message}: ${error.detail}`;
  }
  return error.message;
}
