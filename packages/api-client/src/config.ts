import type { HeaterId, PumpId, ReservoirChannel } from "./generated";

export type RgbwId = "red" | "green" | "blue" | "white";

export interface DeviceConfig {
  host: string;
  port: number;
  token: string;
}

export type ApiPath =
  | "/api/telemetry"
  | "/api/flood/alarm"
  | "/api/health"
  | "/api/probe"
  | "/api/calibration"
  | "/api/heaters"
  | "/api/pumps"
  | "/api/pumps/settings"
  | `/api/pumps/${PumpId}/override`
  | `/api/pumps/${PumpId}/runtime/reset`
  | "/api/pumps/top-off"
  | "/api/pumps/top-off/resume"
  | "/api/water-change"
  | "/api/water-change/resume"
  | "/api/full-drain"
  | "/api/full-drain/resume"
  | "/api/full-drain/state"
  | "/api/full-fill"
  | "/api/full-fill/resume"
  | "/api/heaters/settings"
  | `/api/heaters/${HeaterId}/override`
  | "/api/lighting/override"
  | "/api/lighting/palette"
  | "/api/sump-light"
  | "/api/co2"
  | "/api/co2/settings"
  | "/api/co2/override"
  | "/api/co2/lock"
  | "/api/co2/ph-latch"
  | "/api/debug"
  | "/api/debug/all-off"
  | "/api/debug/interlocks"
  | "/api/debug/sump-light"
  | "/api/debug/co2"
  | `/api/debug/pumps/${PumpId}`
  | `/api/debug/reservoir/${ReservoirChannel}`
  | `/api/debug/heaters/${HeaterId}`
  | `/api/debug/rgbw/${RgbwId}`
  | `/api/lighting/schedule/${number}`;

export const EVENTS_PATH = "/api/events";

export function baseUrl(device: DeviceConfig): string {
  return `http://${device.host}:${device.port}`;
}

export function endpointUrl(device: DeviceConfig, path: ApiPath): string {
  return `${baseUrl(device)}${path}`;
}

export function eventsUrl(device: DeviceConfig): string {
  const token = encodeURIComponent(device.token);
  return `${baseUrl(device)}${EVENTS_PATH}?token=${token}`;
}
