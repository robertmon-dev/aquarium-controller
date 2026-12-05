import type { ApiPath, RgbwId } from "./config";
import { assertDebugState } from "./debug-schema";
import type {
  DebugDutyRequest,
  DebugInterlocksRequest,
  DebugStateDto,
  DebugSwitchRequest,
  HeaterId,
  PumpId,
  ReservoirChannel,
} from "./generated";
import { request, type Transport } from "./transport";

export type DebugSwitchTarget =
  | { group: "pumps"; id: PumpId }
  | { group: "reservoir"; id: ReservoirChannel }
  | { group: "heaters"; id: HeaterId }
  | { group: "sump_light"; id: "light" }
  | { group: "co2"; id: "valve" };

export interface DebugClient {
  state: () => Promise<DebugStateDto>;
  setSwitch: (target: DebugSwitchTarget, on: boolean) => Promise<DebugStateDto>;
  setDuty: (channel: RgbwId, dutyPercent: number) => Promise<DebugStateDto>;
  allOff: () => Promise<DebugStateDto>;
  setInterlocks: (enabled: boolean) => Promise<DebugStateDto>;
}

export function switchPath(target: DebugSwitchTarget): ApiPath {
  switch (target.group) {
    case "pumps":
      return `/api/debug/pumps/${target.id}`;
    case "reservoir":
      return `/api/debug/reservoir/${target.id}`;
    case "heaters":
      return `/api/debug/heaters/${target.id}`;
    case "sump_light":
      return "/api/debug/sump-light";
    case "co2":
      return "/api/debug/co2";
  }
}

const put = (
  transport: Transport,
  path: ApiPath,
  body: DebugSwitchRequest | DebugDutyRequest | DebugInterlocksRequest,
): Promise<DebugStateDto> =>
  request<unknown>(transport, path, {
    method: "PUT",
    body: JSON.stringify(body),
  }).then(assertDebugState);

export const createDebugClient = (transport: Transport): DebugClient => ({
  state: () =>
    request<unknown>(transport, "/api/debug").then(assertDebugState),

  setSwitch: (target, on) =>
    put(transport, switchPath(target), { on, duration_s: null }),

  setDuty: (channel, dutyPercent) =>
    put(transport, `/api/debug/rgbw/${channel}`, {
      duty_percent: dutyPercent,
      duration_s: null,
    }),

  allOff: () =>
    request<unknown>(transport, "/api/debug/all-off", { method: "POST" }).then(
      assertDebugState,
    ),

  setInterlocks: (enabled) =>
    put(transport, "/api/debug/interlocks", { enabled }),
});
