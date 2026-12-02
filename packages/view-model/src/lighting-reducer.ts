import type { ChannelLevels, LightingOverride, LightingProfile } from "@aquarium/api-client";

export type LightingMode = "schedule" | "profile" | "channels";

export interface LightingState {
  mode: LightingMode;
  profile?: LightingProfile;
  levels: ChannelLevels;
  editedChannels?: (keyof ChannelLevels)[];
  duration: number | null;
  durationChosen?: boolean;
  dirty: boolean;
  confirming: boolean;
}

export type LightingAction =
  | { type: "pickProfile"; profile: LightingProfile }
  | { type: "setChannel"; channel: keyof ChannelLevels; value: number }
  | { type: "setDuration"; seconds: number | null }
  | { type: "restore"; levels: ChannelLevels }
  | { type: "committed" }
  | { type: "confirmRestore" }
  | { type: "cancelRestore" };

const DEFAULT_DURATION_S = 900;
const TIMED_DURATIONS_S = [300, 900, 3600];

export function initialLightingState(levels: ChannelLevels): LightingState {
  return {
    mode: "schedule",
    levels,
    duration: DEFAULT_DURATION_S,
    dirty: false,
    confirming: false,
  };
}

export function shownDuration(
  state: LightingState,
  running: LightingOverride | null,
): number | null {
  if (state.durationChosen || !running) return state.duration;
  const left = running.expires_in_s;
  if (left === null) return null;
  return TIMED_DURATIONS_S.find((choice) => choice >= left) ?? 3600;
}

function clampPct(value: number): number {
  return Math.min(100, Math.max(0, Math.round(value)));
}

export function sliderLevels(
  state: LightingState,
  deviceLevels: ChannelLevels,
): ChannelLevels {
  const levels = { ...deviceLevels };
  for (const channel of state.editedChannels ?? []) {
    levels[channel] = state.levels[channel];
  }
  return levels;
}

export function lightingReducer(
  state: LightingState,
  action: LightingAction,
): LightingState {
  switch (action.type) {
    case "pickProfile":
      return {
        ...state,
        mode: "profile",
        editedChannels: [],
        profile: action.profile,
        dirty: true,
      };

    case "setChannel": {
      const edited = state.editedChannels ?? [];
      return {
        ...state,
        mode: "channels",
        levels: { ...state.levels, [action.channel]: clampPct(action.value) },
        editedChannels: edited.includes(action.channel)
          ? edited
          : [...edited, action.channel],
        dirty: true,
      };
    }

    case "setDuration":
      return { ...state, duration: action.seconds, durationChosen: true };

    case "restore":
      return {
        ...state,
        mode: "schedule",
        editedChannels: [],
        levels: action.levels,
        dirty: false,
        confirming: false,
      };

    case "committed":
      return { ...state, dirty: false, editedChannels: [] };

    case "confirmRestore":
      return { ...state, confirming: true };

    case "cancelRestore":
      return { ...state, confirming: false };
  }
}
