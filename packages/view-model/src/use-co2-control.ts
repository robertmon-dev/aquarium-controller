import {
  useClearCo2Override,
  useClearCo2PhLatch,
  useCo2Status,
  useSetCo2Lock,
  useSetCo2Override,
  type Co2MetricsDto,
  type Transport,
} from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";
import { useEffect, useRef, useState } from "react";
import type { CardData } from "./cards";
import {
  CO2_DEFAULT_OVERRIDE_S,
  co2CardData,
  co2Failure,
  co2LockoutNotice,
  co2MetricsSignature,
  co2Permissions,
  co2View,
  type Co2Failure,
  type Co2Permissions,
  type Co2View,
} from "./co2";
import { useDeadlineCountdown } from "./use-deadline-countdown";

export interface Co2Control extends Co2Permissions {
  view: Co2View;
  card: CardData;
  lockoutNotice: ReturnType<typeof co2LockoutNotice>;
  remaining: number | null;
  duration: number;
  busy: boolean;
  failure: Co2Failure | null;
  confirmingClear: boolean;
  setDuration: (seconds: number | null) => void;
  forceOn: () => void;
  forceOff: () => void;
  resume: () => void;
  toggleLock: () => void;
  askClearLatch: () => void;
  cancelClearLatch: () => void;
  clearLatch: () => void;
}

export function useCo2Control(
  transport: Transport,
  metrics: Co2MetricsDto,
  t: Translate,
): Co2Control {
  const available = metrics.available === true;
  const status = useCo2Status(transport, { enabled: available });
  const setOverride = useSetCo2Override(transport);
  const clearOverride = useClearCo2Override(transport);
  const setLock = useSetCo2Lock(transport);
  const clearPhLatch = useClearCo2PhLatch(transport);
  const [duration, chooseDuration] = useState(CO2_DEFAULT_OVERRIDE_S);
  const [confirmingClear, setConfirmingClear] = useState(false);

  const mutations = [setOverride, clearOverride, setLock, clearPhLatch];
  const busy = mutations.some((mutation) => mutation.isPending);
  const error = mutations.find((mutation) => mutation.error)?.error ?? null;
  const clear = () => mutations.forEach((mutation) => mutation.reset());

  const dismissFailure = useRef<() => void>(() => undefined);

  useEffect(() => {
    dismissFailure.current = () =>
      mutations.forEach((mutation) => {
        if (mutation.isError) mutation.reset();
      });
  });

  const refetch = status.refetch;
  const signature = co2MetricsSignature(metrics);
  const seen = useRef(signature);

  useEffect(() => {
    if (seen.current === signature) return;
    seen.current = signature;
    dismissFailure.current();
    if (available) void refetch();
  }, [signature, available, refetch]);

  const view = co2View(metrics, status.data ?? null);
  const remaining = useDeadlineCountdown(
    view.overrideExpiresInS,
    status.dataUpdatedAt,
    () => {
      void refetch();
    },
  );

  return {
    ...co2Permissions(view, busy),
    view,
    card: co2CardData(view, t),
    lockoutNotice: co2LockoutNotice(view, t),
    remaining,
    duration,
    busy,
    failure: error ? co2Failure(error, t) : null,
    confirmingClear,

    setDuration: (seconds) => {
      if (seconds !== null) chooseDuration(seconds);
    },

    forceOn: () => {
      clear();
      setOverride.mutate({ state: "on", duration_s: duration });
    },

    forceOff: () => {
      clear();
      setOverride.mutate({ state: "off", duration_s: duration });
    },

    resume: () => {
      clear();
      clearOverride.mutate();
    },

    toggleLock: () => {
      clear();
      setLock.mutate({ locked: !view.manualLock });
    },

    askClearLatch: () => setConfirmingClear(true),

    cancelClearLatch: () => setConfirmingClear(false),

    clearLatch: () => {
      setConfirmingClear(false);
      clear();
      clearPhLatch.mutate();
    },
  };
}
