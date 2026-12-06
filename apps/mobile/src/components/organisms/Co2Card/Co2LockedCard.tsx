import { spacing } from "@aquarium/theme";
import type { Metric } from "@aquarium/view-model";
import type { ReactNode } from "react";
import { Alert } from "@/components/atoms";
import { MetricCard } from "@/components/molecules";
import { useT } from "@/i18n/use-locale";

export const Co2LockedCard = ({
  metrics,
}: {
  metrics?: Metric[];
}): ReactNode => {
  const t = useT();

  return (
    <MetricCard
      title={t("debug.groups.co2")}
      status="off"
      statusLabel={t("co2.states.unavailable")}
      {...(metrics ? { metrics } : {})}
    >
      <Alert variant="info" style={{ marginTop: spacing.sm }}>
        {t("debug.unavailableHere")}
      </Alert>
    </MetricCard>
  );
};
