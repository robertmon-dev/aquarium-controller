import type { WaterLevelRole } from "@aquarium/api-client";
import type { ChamberId, FloatRole, LevelPoint, ProbeZone } from "@aquarium/view-model";

export const VIEW_BOX = "0 0 576 352";

export interface ChamberBox {
  x: number;
  width: number;
  bottom: number;
}

export const CHAMBER_BOXES: Record<ChamberId, ChamberBox> = {
  main_tank: { x: 10, width: 90, bottom: 245 },
  sump_mechanical: { x: 130, width: 100, bottom: 285 },
  sump_biological: { x: 230, width: 100, bottom: 285 },
  sump_return: { x: 330, width: 100, bottom: 285 },
  reservoir: { x: 460, width: 106, bottom: 285 },
};

export const SENSOR_Y: Record<WaterLevelRole, number> = {
  main_tank: 44,
  sump_mechanical: 162,
  sump_biological: 162,
  sump_pump: 228,
  sump_return_level: 172,
  sump_reserve: 225,
  reservoir_ready: 160,
  reservoir_full: 100,
};

export const FLOAT_Y: Record<FloatRole, number> = {
  sump_min: 262,
  sump_max: 138,
  reservoir_min: 260,
  reservoir_max: 66,
};

export const POINT_Y: Record<LevelPoint, number> = { ...SENSOR_Y, ...FLOAT_Y };

export const WALLS = [
  "M10 20 V245 H100 V20",
  "M130 120 V285 H430 V120",
  "M460 50 V285 H566 V50",
];

export const BAFFLES = [
  { x: 230, top: 135, bottom: 285 },
  { x: 330, top: 120, bottom: 270 },
];

export const PIPES = {
  overflow: {
    d: "M100 44 H112 V105 H170 V116",
    label: { x: 116, y: 80, anchor: "start" },
  },
  returnPump: {
    d: "M400 116 V10 H60 V28",
    label: { x: 250, y: 22, anchor: "middle" },
  },
  topOff: {
    d: "M520 52 V36 H415 V116",
    label: { x: 467, y: 30, anchor: "middle" },
  },
} as const;

export const CAPTIONS = {
  tank: { x: 55, y: 267 },
  sump: { x: 280, y: 343 },
  reservoir: { x: 513, y: 343 },
} as const;

export const FLOOR = { d: "M120 298 H572", y: 298 };

export const PROBE_X: Record<ProbeZone, number> = { sump: 280, reservoir: 513 };
export const PROBE_LABEL_Y = 314;
export const PROBE_STATE_Y = 326;

export const MARKER_OFFSET = 12;
export const LABEL_OFFSET = 22;
