import type {
  LoopHealthDto,
  LoopName,
  ResetReason,
  TankTelemetryDto,
  WatchdogState,
} from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";
import type { CardData } from "./cards";
import { EM_DASH } from "./format";
import type { Metric, StatusTone } from "./semantics";

export const TIGHT_SHARE = 0.75;

type Key = Parameters<Translate>[0];

const LOOPS = {
  flood: "cards.watchdog.loops.flood",
  heaters: "cards.watchdog.loops.heaters",
  co2: "cards.watchdog.loops.co2",
  pumps: "cards.watchdog.loops.pumps",
  reservoir: "cards.watchdog.loops.reservoir",
  levels: "cards.watchdog.loops.levels",
  floats: "cards.watchdog.loops.floats",
  telemetry: "cards.watchdog.loops.telemetry",
  lighting: "cards.watchdog.loops.lighting",
  sump_light: "cards.watchdog.loops.sump_light",
  debug: "cards.watchdog.loops.debug",
  main: "cards.watchdog.loops.main",
} as const satisfies Record<LoopName, Key>;

const REASONS = {
  power_on: "cards.watchdog.reasons.power_on",
  software: "cards.watchdog.reasons.software",
  external: "cards.watchdog.reasons.external",
  panic: "cards.watchdog.reasons.panic",
  task_watchdog: "cards.watchdog.reasons.task_watchdog",
  interrupt_watchdog: "cards.watchdog.reasons.interrupt_watchdog",
  other_watchdog: "cards.watchdog.reasons.other_watchdog",
  brownout: "cards.watchdog.reasons.brownout",
  deep_sleep: "cards.watchdog.reasons.deep_sleep",
  unknown: "cards.watchdog.reasons.unknown",
} as const satisfies Record<ResetReason, Key>;

const STATES = {
  armed: "cards.watchdog.states.armed",
  stalled: "cards.watchdog.states.stalled",
  unavailable: "cards.watchdog.states.unavailable",
} as const satisfies Record<WatchdogState, Key>;

const known = <T extends object>(
  map: T,
  key: string,
): key is Extract<keyof T, string> => Object.hasOwn(map, key);

export function loopLabel(name: string, t: Translate): string {
  return known(LOOPS, name) ? t(LOOPS[name]) : name;
}

export function resetLabel(
  reason: string,
  stalled: string | null | undefined,
  t: Translate,
): string {
  const base = known(REASONS, reason) ? t(REASONS[reason]) : reason;
  return stalled ? `${base} · ${loopLabel(stalled, t)}` : base;
}

const share = (loop: LoopHealthDto) =>
  loop.budget_ms > 0 ? loop.max_silent_ms / loop.budget_ms : 0;
const percent = (value: number) => `${Math.round(value * 100)}%`;

export function watchdogCard(
  { system_health }: Pick<TankTelemetryDto, "system_health">,
  t: Translate,
): CardData {
  const { watchdog, last_reset } = system_health;
  const title = t("cards.watchdog.title");
  if (!watchdog) {
    return { title, status: "off", statusLabel: t("common.noData"), metrics: [] };
  }

  const { loops } = watchdog;
  const ranked = [...loops].sort((a, b) => share(b) - share(a));
  const tightest = ranked[0];
  const tight = ranked.filter((loop) => share(loop) > TIGHT_SHARE);
  const stalled = loops.find((loop) => loop.silent_ms > loop.budget_ms);

  const loopsMetric: Metric =
    watchdog.state === "stalled"
      ? {
          label: t("cards.watchdog.loopsLabel"),
          value: t("cards.watchdog.stalled", {
            loop: stalled ? loopLabel(stalled.name, t) : EM_DASH,
          }),
          state: "error",
        }
      : {
          label: t("cards.watchdog.loopsLabel"),
          value: t("cards.watchdog.supervised", { count: loops.length }),
        };
  const tightestMetric: Metric = tightest
    ? {
        label: t("cards.watchdog.tightest"),
        value: `${loopLabel(tightest.name, t)} · ${percent(share(tightest))}`,
        ...(share(tightest) > TIGHT_SHARE ? { state: "warning" as const } : {}),
      }
    : { label: t("cards.watchdog.tightest"), value: EM_DASH };
  const resetMetric: Metric = last_reset
    ? {
        label: t("cards.watchdog.lastReset"),
        value: resetLabel(last_reset.reason, last_reset.stalled_loop, t),
        ...(last_reset.unexpected ? { state: "warning" as const } : {}),
      }
    : { label: t("cards.watchdog.lastReset"), value: EM_DASH };
  const extra: Metric[] = tight
    .filter((loop) => loop !== tightest)
    .map((loop) => ({
      label: loopLabel(loop.name, t),
      value: percent(share(loop)),
      state: "warning" as const,
    }));

  const status: StatusTone =
    watchdog.state === "armed" && tight.length === 0 ? "ok" : "degraded";
  const statusLabel = known(STATES, watchdog.state)
    ? t(STATES[watchdog.state])
    : watchdog.state;
  return {
    title,
    status,
    statusLabel,
    metrics: [loopsMetric, tightestMetric, resetMetric, ...extra],
  };
}
