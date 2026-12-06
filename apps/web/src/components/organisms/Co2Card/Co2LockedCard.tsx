import { useT } from "@aquarium/i18n/use-locale";
import type { Metric } from "@aquarium/view-model";
import { Alert } from "@/components/atoms";
import { MetricCard } from "@/components/molecules";
import "./Co2Card.scss";

export function Co2LockedCard({
  metrics,
  dotOnly = false,
}: {
  metrics?: Metric[];
  dotOnly?: boolean;
}) {
  const t = useT();

  return (
    <MetricCard
      title={t("debug.groups.co2")}
      status="off"
      statusLabel={t("co2.states.unavailable")}
      dotOnly={dotOnly}
      {...(metrics ? { metrics } : {})}
    >
      <Alert variant="info" compact className="co2__notice">
        {t("debug.unavailableHere")}
      </Alert>
    </MetricCard>
  );
}
