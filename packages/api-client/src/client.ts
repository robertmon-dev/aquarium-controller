import type {
  Calibration,
  CalibrationPatch,
  ChannelStatus,
  Co2Settings,
  Co2SettingsPatch,
  Co2StatusDto,
  HeaterId,
  HeaterSettings,
  HeaterSettingsPatch,
  HeaterStatus,
  HeatersStatus,
  LightingOverride,
  LightingPalette,
  LightingPalettePatch,
  LightingScheduleDto,
  ProbeVoltagesDto,
  PumpId,
  PumpSettings,
  PumpSettingsPatch,
  PumpsStatus,
  SetHeaterOverrideRequest,
  SetCo2LockRequest,
  SetCo2OverrideRequest,
  SetOverrideRequest,
  SetPumpOverrideRequest,
  SetSumpLightRequest,
  StartTopOffRequest,
  SumpLightStatus,
  StartFullDrainRequest,
  StartFullFillRequest,
  SystemHealthDto,
  TankTelemetryDto,
  WaterChangePlan,
} from "./generated";
import {
  assertChannelStatus,
  assertPumpSettings,
  assertPumpsStatus,
} from "./schema";
import { assertCo2Settings, assertCo2Status } from "./co2-schema";
import { request, type Transport } from "./transport";

export type OverridablePump = Extract<PumpId, "return" | "uv">;

export interface DeviceClient {
  telemetry: () => Promise<TankTelemetryDto>;
  resetFlood: () => Promise<void>;
  health: () => Promise<SystemHealthDto>;
  lightingOverride: () => Promise<LightingOverride | null>;
  setLightingOverride: (body: SetOverrideRequest) => Promise<LightingOverride>;
  clearLightingOverride: () => Promise<void>;
  lightingSchedule: (month: number) => Promise<LightingScheduleDto>;
  lightingPalette: () => Promise<LightingPalette>;
  patchLightingPalette: (
    body: LightingPalettePatch,
  ) => Promise<LightingPalette>;
  sumpLight: () => Promise<SumpLightStatus>;
  setSumpLight: (body: SetSumpLightRequest) => Promise<SumpLightStatus>;
  co2: () => Promise<Co2StatusDto>;
  co2Settings: () => Promise<Co2Settings>;
  patchCo2Settings: (body: Co2SettingsPatch) => Promise<Co2Settings>;
  setCo2Override: (body: SetCo2OverrideRequest) => Promise<Co2StatusDto>;
  clearCo2Override: () => Promise<void>;
  setCo2Lock: (body: SetCo2LockRequest) => Promise<Co2StatusDto>;
  clearCo2PhLatch: () => Promise<Co2StatusDto>;
  probeVoltages: () => Promise<ProbeVoltagesDto>;
  calibration: () => Promise<Calibration>;
  patchCalibration: (body: CalibrationPatch) => Promise<Calibration>;
  heaters: () => Promise<HeatersStatus>;
  heaterSettings: () => Promise<HeaterSettings>;
  patchHeaterSettings: (body: HeaterSettingsPatch) => Promise<HeaterSettings>;
  setHeaterOverride: (
    id: HeaterId,
    body: SetHeaterOverrideRequest,
  ) => Promise<HeaterStatus>;
  clearHeaterOverride: (id: HeaterId) => Promise<void>;
  pumps: () => Promise<PumpsStatus>;
  pumpSettings: () => Promise<PumpSettings>;
  patchPumpSettings: (body: PumpSettingsPatch) => Promise<PumpSettings>;
  setPumpOverride: (
    id: OverridablePump,
    body: SetPumpOverrideRequest,
  ) => Promise<ChannelStatus>;
  clearPumpOverride: (id: OverridablePump) => Promise<void>;
  resetPumpRuntime: (id: PumpId) => Promise<void>;
  startTopOff: (body: StartTopOffRequest) => Promise<void>;
  resumeTopOff: () => Promise<void>;
  cancelTopOff: () => Promise<void>;
  startWaterChange: (body: WaterChangePlan) => Promise<void>;
  resumeWaterChange: () => Promise<void>;
  cancelWaterChange: () => Promise<void>;
  startFullDrain: (body: StartFullDrainRequest) => Promise<void>;
  resumeFullDrain: () => Promise<void>;
  cancelFullDrain: () => Promise<void>;
  clearDrained: () => Promise<void>;
  startFullFill: (body: StartFullFillRequest) => Promise<void>;
  resumeFullFill: () => Promise<void>;
  cancelFullFill: () => Promise<void>;
}

export const createClient = (transport: Transport): DeviceClient => {
  return {
    telemetry: () => request<TankTelemetryDto>(transport, "/api/telemetry"),

    resetFlood: () =>
      request<void>(transport, "/api/flood/alarm", { method: "DELETE" }),

    health: () => request<SystemHealthDto>(transport, "/api/health"),

    lightingOverride: async () => {
      const over = await request<LightingOverride | undefined>(
        transport,
        "/api/lighting/override",
      );
      return over ?? null;
    },

    setLightingOverride: (body) =>
      request<LightingOverride>(transport, "/api/lighting/override", {
        method: "PUT",
        body: JSON.stringify(body),
      }),

    clearLightingOverride: () =>
      request<void>(transport, "/api/lighting/override", { method: "DELETE" }),

    lightingSchedule: (month) =>
      request<LightingScheduleDto>(
        transport,
        `/api/lighting/schedule/${month}`,
      ),

    lightingPalette: () =>
      request<LightingPalette>(transport, "/api/lighting/palette"),

    patchLightingPalette: (body) =>
      request<LightingPalette>(transport, "/api/lighting/palette", {
        method: "PATCH",
        body: JSON.stringify(body),
      }),

    sumpLight: () => request<SumpLightStatus>(transport, "/api/sump-light"),

    setSumpLight: (body) =>
      request<SumpLightStatus>(transport, "/api/sump-light", {
        method: "PUT",
        body: JSON.stringify(body),
      }),

    co2: () => request<unknown>(transport, "/api/co2").then(assertCo2Status),

    co2Settings: () =>
      request<unknown>(transport, "/api/co2/settings").then(assertCo2Settings),

    patchCo2Settings: (body) =>
      request<unknown>(transport, "/api/co2/settings", {
        method: "PATCH",
        body: JSON.stringify(body),
      }).then(assertCo2Settings),

    setCo2Override: (body) =>
      request<unknown>(transport, "/api/co2/override", {
        method: "PUT",
        body: JSON.stringify(body),
      }).then(assertCo2Status),

    clearCo2Override: () =>
      request<void>(transport, "/api/co2/override", { method: "DELETE" }),

    setCo2Lock: (body) =>
      request<unknown>(transport, "/api/co2/lock", {
        method: "PUT",
        body: JSON.stringify(body),
      }).then(assertCo2Status),

    clearCo2PhLatch: () =>
      request<unknown>(transport, "/api/co2/ph-latch", {
        method: "DELETE",
      }).then(assertCo2Status),

    probeVoltages: () => request<ProbeVoltagesDto>(transport, "/api/probe"),

    calibration: () => request<Calibration>(transport, "/api/calibration"),

    patchCalibration: (body) =>
      request<Calibration>(transport, "/api/calibration", {
        method: "PATCH",
        body: JSON.stringify(body),
      }),

    heaters: () => request<HeatersStatus>(transport, "/api/heaters"),

    heaterSettings: () =>
      request<HeaterSettings>(transport, "/api/heaters/settings"),

    patchHeaterSettings: (body) =>
      request<HeaterSettings>(transport, "/api/heaters/settings", {
        method: "PATCH",
        body: JSON.stringify(body),
      }),

    setHeaterOverride: (id, body) =>
      request<HeaterStatus>(transport, `/api/heaters/${id}/override`, {
        method: "PUT",
        body: JSON.stringify(body),
      }),

    clearHeaterOverride: (id) =>
      request<void>(transport, `/api/heaters/${id}/override`, {
        method: "DELETE",
      }),

    pumps: () =>
      request<unknown>(transport, "/api/pumps").then(assertPumpsStatus),

    pumpSettings: () =>
      request<unknown>(transport, "/api/pumps/settings").then(
        assertPumpSettings,
      ),

    patchPumpSettings: (body) =>
      request<unknown>(transport, "/api/pumps/settings", {
        method: "PATCH",
        body: JSON.stringify(body),
      }).then(assertPumpSettings),

    setPumpOverride: (id, body) =>
      request<unknown>(transport, `/api/pumps/${id}/override`, {
        method: "PUT",
        body: JSON.stringify(body),
      }).then(assertChannelStatus),

    clearPumpOverride: (id) =>
      request<void>(transport, `/api/pumps/${id}/override`, {
        method: "DELETE",
      }),

    resetPumpRuntime: (id) =>
      request<void>(transport, `/api/pumps/${id}/runtime/reset`, {
        method: "POST",
      }),

    startTopOff: (body) =>
      request<void>(transport, "/api/pumps/top-off", {
        method: "POST",
        body: JSON.stringify(body),
      }),

    resumeTopOff: () =>
      request<void>(transport, "/api/pumps/top-off/resume", {
        method: "POST",
      }),

    cancelTopOff: () =>
      request<void>(transport, "/api/pumps/top-off", { method: "DELETE" }),

    startWaterChange: (body) =>
      request<void>(transport, "/api/water-change", {
        method: "POST",
        body: JSON.stringify(body),
      }),

    resumeWaterChange: () =>
      request<void>(transport, "/api/water-change/resume", {
        method: "POST",
      }),

    cancelWaterChange: () =>
      request<void>(transport, "/api/water-change", { method: "DELETE" }),

    startFullDrain: (body) =>
      request<void>(transport, "/api/full-drain", {
        method: "POST",
        body: JSON.stringify(body),
      }),

    resumeFullDrain: () =>
      request<void>(transport, "/api/full-drain/resume", {
        method: "POST",
      }),

    cancelFullDrain: () =>
      request<void>(transport, "/api/full-drain", { method: "DELETE" }),

    clearDrained: () =>
      request<void>(transport, "/api/full-drain/state", { method: "DELETE" }),

    startFullFill: (body) =>
      request<void>(transport, "/api/full-fill", {
        method: "POST",
        body: JSON.stringify(body),
      }),

    resumeFullFill: () =>
      request<void>(transport, "/api/full-fill/resume", {
        method: "POST",
      }),

    cancelFullFill: () =>
      request<void>(transport, "/api/full-fill", { method: "DELETE" }),
  };
};
