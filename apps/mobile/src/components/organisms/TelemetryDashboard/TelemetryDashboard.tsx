import type { TankTelemetryDto } from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import { View } from "react-native";
import { Alert } from "@/components/atoms";
import { MetricCard, WaterLevelGrid } from "@/components/molecules";
import {
  atoCard,
  co2CardData,
  co2View,
  filtrationCard,
  floodMessage,
  lightingCard,
  pumpsCard,
  systemCard,
  tdsCard,
  temperatureCard,
  waterLevelCard,
} from "@aquarium/view-model";
import { useT } from "@/i18n/use-locale";
import { HeroCard } from "./HeroCard";
import type { ReactNode } from "react";

export const TelemetryDashboard = ({
  snapshot,
}: {
  snapshot: TankTelemetryDto;
}): ReactNode => {
  const t = useT();
  const levels = waterLevelCard(snapshot.water_level, t);
  const alarm = floodMessage(snapshot, t);
  const cards = [
    filtrationCard(snapshot, t),
    co2CardData(co2View(snapshot.co2, null), t),
    tdsCard(snapshot, t),
    atoCard(snapshot, t),
    pumpsCard(snapshot, t),
    lightingCard(snapshot, t),
    systemCard(snapshot, t),
  ];

  return (
    <View style={{ gap: spacing.sm }}>
      {alarm ? (
        <Alert variant="danger" title={t("telemetry.leakTitle")}>
          {alarm}
        </Alert>
      ) : null}

      <HeroCard card={temperatureCard(snapshot, t)} />

      <MetricCard
        title={levels.title}
        status={levels.status}
        statusLabel={levels.statusLabel}
      >
        <WaterLevelGrid chips={levels.chips} />
      </MetricCard>

      {cards.map((card) => (
        <MetricCard
          key={card.title}
          title={card.title}
          status={card.status}
          statusLabel={card.statusLabel}
          metrics={card.metrics}
        />
      ))}
    </View>
  );
};
