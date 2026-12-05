import type { TankTelemetryDto } from "@aquarium/api-client";
import type { Translate } from "@aquarium/i18n";
import type { CardData } from "./cards";
import { EM_DASH } from "./format";
import type { Metric, StatusTone } from "./semantics";

type Snapshot = Pick<TankTelemetryDto, "flood" | "leak_detected">;

export function floodMessage(
  { flood, leak_detected }: Snapshot,
  t: Translate,
): string | null {
  const probes = flood?.probes;
  if (probes?.reservoir && probes.sump) return t("telemetry.floodBoth");
  if (probes?.reservoir) return t("telemetry.floodReservoir");
  if (probes?.sump) return t("telemetry.floodSump");
  if (flood?.latched) {
    return t(probes ? "telemetry.floodDry" : "telemetry.floodUnknown");
  }
  return leak_detected ? t("telemetry.leakBody") : null;
}

export function canResetFlood({ flood }: Snapshot): boolean {
  if (!flood?.latched || !flood.probes) return false;
  return !flood.probes.reservoir && !flood.probes.sump;
}

function probeMetric(label: string, wet: boolean | undefined, t: Translate): Metric {
  if (wet === undefined) return { label, value: EM_DASH };
  return wet
    ? { label, value: t("cards.flood.wet"), state: "error" }
    : { label, value: t("cards.flood.dry"), state: "success" };
}

export function floodCard(
  { flood }: Pick<TankTelemetryDto, "flood">,
  t: Translate,
): CardData | null {
  if (!flood) return null;
  const { probes, latched } = flood;
  const metrics: Metric[] = [
    probeMetric(t("cards.flood.reservoir"), probes?.reservoir, t),
    probeMetric(t("cards.flood.sump"), probes?.sump, t),
    latched
      ? { label: t("cards.flood.lockout"), value: t("cards.flood.active"), state: "error" }
      : { label: t("cards.flood.lockout"), value: t("cards.flood.none") },
  ];
  const card = (status: StatusTone, statusLabel: string): CardData => ({
    title: t("cards.flood.title"),
    status,
    statusLabel,
    metrics,
  });

  if (!probes) {
    return latched
      ? card("degraded", t("cards.flood.waiting"))
      : card("off", t("common.noData"));
  }
  if (probes.reservoir && probes.sump) return card("degraded", t("cards.flood.wetBoth"));
  if (probes.reservoir || probes.sump) {
    const zone = t(probes.reservoir ? "cards.flood.reservoir" : "cards.flood.sump");
    return card("degraded", t("cards.flood.wetOne", { zone }));
  }
  if (latched) return card("degraded", t("cards.flood.latched"));
  return card("ok", t("cards.flood.dry"));
}
