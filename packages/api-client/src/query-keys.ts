import type { DeviceConfig } from "./config";

export const queryKeys = {
  telemetry: (device: DeviceConfig) =>
    ["telemetry", device.host, device.port] as const,
  health: (device: DeviceConfig) =>
    ["health", device.host, device.port] as const,
  lightingOverride: (device: DeviceConfig) =>
    ["lighting-override", device.host, device.port] as const,
  lightingSchedule: (device: DeviceConfig, month: number) =>
    ["lighting-schedule", device.host, device.port, month] as const,
  sumpLight: (device: DeviceConfig) =>
    ["sump-light", device.host, device.port] as const,
  probe: (device: DeviceConfig) => ["probe", device.host, device.port] as const,
  calibration: (device: DeviceConfig) =>
    ["calibration", device.host, device.port] as const,
  debug: (device: DeviceConfig) => ["debug", device.host, device.port] as const,
  co2: (device: DeviceConfig) => ["co2", device.host, device.port] as const,
  co2Settings: (device: DeviceConfig) =>
    ["co2-settings", device.host, device.port] as const,
};
