import {
  useClearLightingOverride,
  useLightingOverride,
  useSetLightingOverride,
  type ChannelLevels,
  type LightingMetricsDto,
  type LightingProfile,
  type Transport,
} from "@aquarium/api-client";
import {
  CHANNEL_KEYS,
  channelRequest,
  profileRequest,
} from "./lighting-request";
import { useCountdown } from "./use-countdown";
import { useEffect, useReducer, useState } from "react";
import {
  initialLightingState,
  lightingReducer,
  shownDuration,
  sliderLevels,
  type LightingState,
} from "./lighting-reducer";

function useCountdownScale(remaining: number | null): number | null {
  const [total, setTotal] = useState<number | null>(null);

  useEffect(() => {
    if (remaining === null) {
      setTotal(null);
      return;
    }

    setTotal((current) =>
      current === null || remaining > current ? remaining : current,
    );
  }, [remaining]);

  return total;
}

export interface OverrideControl {
  state: LightingState;
  remaining: number | null;
  total: number | null;
  busy: boolean;
  active: boolean;
  failure: Error | null;
  manualChannels: boolean;
  selectedProfile: LightingProfile | null;
  setDuration: (seconds: number | null) => void;
  pickProfile: (profile: LightingProfile) => void;
  setChannel: (channel: keyof ChannelLevels, value: number) => void;
  commitChannels: () => void;
  commitLevels: (levels: ChannelLevels) => void;
  confirmRestore: () => void;
  cancelRestore: () => void;
  restore: () => void;
}

export function useOverrideControl(
  transport: Transport,
  lighting: LightingMetricsDto,
): OverrideControl {
  const override = useLightingOverride(transport);
  const setOverride = useSetLightingOverride(transport);
  const clearOverride = useClearLightingOverride(transport);

  const [state, dispatch] = useReducer(
    lightingReducer,
    lighting.channels,
    initialLightingState,
  );

  const refetch = override.refetch;
  const remaining = useCountdown(override.data?.expires_in_s ?? null, () => {
    void refetch();
  });
  const total = useCountdownScale(remaining);

  const deviceLevels: ChannelLevels = lighting.channels;
  const levels = sliderLevels(state, deviceLevels);
  const running = lighting.override_active ? (override.data ?? null) : null;
  const duration = shownDuration(state, running);

  const committed = { onSuccess: () => dispatch({ type: "committed" }) };

  const manualChannels =
    lighting.override_active &&
    ((state.mode === "channels" && state.dirty) ||
      (override.data != null && "channels" in override.data.target));

  const selectedProfile: LightingProfile | null =
    state.mode === "profile" && state.profile
      ? state.profile
      : override.data && "profile" in override.data.target
        ? override.data.target.profile
        : null;

  return {
    state: { ...state, levels, duration },
    remaining,
    total,
    busy: setOverride.isPending || clearOverride.isPending,
    active: lighting.override_active,
    failure: setOverride.error ?? clearOverride.error,
    manualChannels,
    selectedProfile,

    setDuration: (seconds) => {
      dispatch({ type: "setDuration", seconds });
      if (running) setOverride.mutate({ target: running.target, duration_s: seconds });
    },

    pickProfile: (profile) => {
      dispatch({ type: "pickProfile", profile });
      setOverride.mutate(profileRequest(profile, duration), committed);
    },

    setChannel: (channel, value) =>
      dispatch({ type: "setChannel", channel, value }),

    commitChannels: () => {
      if (!state.dirty) return;
      setOverride.mutate(
        channelRequest(levels, duration),
        committed,
      );
    },

    commitLevels: (next) => {
      for (const channel of CHANNEL_KEYS) {
        if (next[channel] !== levels[channel]) {
          dispatch({ type: "setChannel", channel, value: next[channel] });
        }
      }
      setOverride.mutate(channelRequest(next, duration), committed);
    },

    confirmRestore: () => dispatch({ type: "confirmRestore" }),

    cancelRestore: () => dispatch({ type: "cancelRestore" }),

    restore: () =>
      clearOverride.mutate(undefined, {
        onSuccess: () => dispatch({ type: "restore", levels: deviceLevels }),
      }),
  };
}
