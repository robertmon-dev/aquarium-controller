import type { WaterLevelRole } from "@aquarium/api-client";
import type { ChamberId } from "@aquarium/view-model";

export const VIEW_BOX = "0 0 576 275";

export interface ChamberBox {
  x: number;
  width: number;
  bottom: number;
}

export const CHAMBER_BOXES: Record<ChamberId, ChamberBox> = {
  main_tank: { x: 10, width: 90, bottom: 200 },
  sump_mechanical: { x: 130, width: 100, bottom: 240 },
  sump_biological: { x: 230, width: 100, bottom: 240 },
  sump_return: { x: 330, width: 100, bottom: 240 },
  reservoir: { x: 460, width: 106, bottom: 240 },
};

export const SENSOR_Y: Record<WaterLevelRole, number> = {
  main_tank: 44,
  sump_mechanical: 162,
  sump_biological: 162,
  sump_pump: 222,
  sump_return_level: 168,
  sump_reserve: 222,
  reservoir_ready: 145,
  reservoir_full: 72,
};

export const WALLS = [
  "M10 20 V200 H100 V20",
  "M130 120 V240 H430 V120",
  "M460 50 V240 H566 V50",
];

export const BAFFLES = [
  { x: 230, top: 135, bottom: 240 },
  { x: 330, top: 120, bottom: 225 },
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
    d: "M520 56 V36 H415 V116",
    label: { x: 467, y: 30, anchor: "middle" },
  },
} as const;

export const CAPTIONS = {
  tank: { x: 55, y: 222 },
  sump: { x: 280, y: 262 },
  reservoir: { x: 513, y: 262 },
} as const;

export const MARKER_OFFSET = 12;
export const LABEL_OFFSET = 22;
