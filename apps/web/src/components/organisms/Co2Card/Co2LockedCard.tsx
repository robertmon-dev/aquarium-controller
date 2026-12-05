import { useT } from "@aquarium/i18n/use-locale";
import type { Metric } from "@aquarium/view-model";
import { Alert } from "@/components/atoms";
import { MetricCard } from "@/components/molecules";

export function Co2LockedCard({ metrics }: { metrics?: Metric[] }) {
  const t = useT();

  return (
    <MetricCard
      title={t("debug.groups.co2")}
      status="off"
      statusLabel={t("co2.states.unavailable")}
      {...(metrics ? { metrics } : {})}
    >
      <Alert variant="info">{t("debug.unavailableHere")}</Alert>
    </MetricCard>
  );
}
