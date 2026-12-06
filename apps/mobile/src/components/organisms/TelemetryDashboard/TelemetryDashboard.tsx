import type { TankTelemetryDto } from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import { View } from "react-native";
import { Alert } from "@/components/atoms";
import { MetricCard, WaterLevelGrid } from "@/components/molecules";
import {
  atoCard,
  filtrationCard,
  floatsCard,
  floodCard,
  floodMessage,
  lightingCard,
  pumpsCard,
  storageNotice,
  systemCard,
  tdsCard,
  temperatureCard,
  waterLevelCard,
  watchdogCard,
} from "@aquarium/view-model";
import { useT } from "@/i18n/use-locale";
import { HeroCard } from "./HeroCard";
import type { ReactNode } from "react";

export const TelemetryDashboard = ({
  snapshot,
  children,
}: {
  snapshot: TankTelemetryDto;
  children?: ReactNode;
}): ReactNode => {
  const t = useT();
  const levels = waterLevelCard(snapshot.water_level, t);
  const alarm = floodMessage(snapshot, t);
  const storage = storageNotice(snapshot, t);
  const cards = [
    filtrationCard(snapshot, t),
    tdsCard(snapshot, t),
    atoCard(snapshot, t),
    pumpsCard(snapshot, t),
    floatsCard(snapshot, t),
    floodCard(snapshot, t),
    lightingCard(snapshot, t),
    systemCard(snapshot, t),
    watchdogCard(snapshot, t),
  ].filter((card) => card !== null);

  return (
    <View style={{ gap: spacing.sm }}>
      {alarm ? (
        <Alert variant="danger" title={t("telemetry.leakTitle")}>
          {alarm}
        </Alert>
      ) : null}

      {storage ? (
        <Alert variant="warning" title={storage.title}>
          {storage.body}
          {storage.overrides ? ` ${storage.overrides}` : null}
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

      {children}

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
