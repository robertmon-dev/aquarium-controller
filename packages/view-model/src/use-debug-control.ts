import {
  useDebugAllOff,
  useDebugState,
  useSetDebugDuty,
  useSetDebugInterlocks,
  useSetDebugSwitch,
  type RgbwId,
  type Transport,
} from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";
import { useState } from "react";
import {
  debugSections,
  describeDebugFailure,
  switchTarget,
  type DebugRow,
  type DebugSection,
} from "./debug";

export interface DebugControl {
  sections: DebugSection[];
  interlocksEnabled: boolean;
  loading: boolean;
  busy: boolean;
  failure: string | null;
  confirming: boolean;
  toggle: (row: DebugRow) => void;
  setDuty: (
    channel: RgbwId,
    dutyPercent: number,
    onSettled?: () => void,
  ) => void;
  allOff: () => void;
  askDisableInterlocks: () => void;
  cancelDisable: () => void;
  confirmDisable: () => void;
  enableInterlocks: () => void;
}

export function useDebugControl(
  transport: Transport,
  t: Translate,
): DebugControl {
  const state = useDebugState(transport, { enabled: true });
  const setSwitch = useSetDebugSwitch(transport);
  const setDuty = useSetDebugDuty(transport);
  const allOff = useDebugAllOff(transport);
  const setInterlocks = useSetDebugInterlocks(transport);
  const [confirming, setConfirming] = useState(false);

  const mutations = [setSwitch, setDuty, allOff, setInterlocks];
  const error =
    mutations.find((mutation) => mutation.error)?.error ?? state.error;
  const clear = () => mutations.forEach((mutation) => mutation.reset());

  return {
    sections: state.data ? debugSections(state.data, t) : [],
    interlocksEnabled: state.data?.interlocks.enabled ?? true,
    loading: state.isPending,
    busy: mutations.some((mutation) => mutation.isPending),
    failure: error ? describeDebugFailure(error, t) : null,
    confirming,

    toggle: (row) => {
      const target = switchTarget(row.group, row.id);
      if (!target) return;
      clear();
      setSwitch.mutate({ target, on: !row.on });
    },

    setDuty: (channel, dutyPercent, onSettled) => {
      clear();
      setDuty.mutate(
        { channel, dutyPercent },
        onSettled ? { onSettled: () => onSettled() } : undefined,
      );
    },

    allOff: () => {
      clear();
      allOff.mutate();
    },

    askDisableInterlocks: () => setConfirming(true),

    cancelDisable: () => setConfirming(false),

    confirmDisable: () => {
      setConfirming(false);
      clear();
      setInterlocks.mutate(false);
    },

    enableInterlocks: () => {
      clear();
      setInterlocks.mutate(true);
    },
  };
}
