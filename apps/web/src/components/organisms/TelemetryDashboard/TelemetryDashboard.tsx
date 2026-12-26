import type { TankTelemetryDto } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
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
  waterLevelSchematic,
  watchdogCard,
} from "@aquarium/view-model";
import { Alert } from "@/components/atoms";
import {
  MetricCard,
  MetricGrid,
  StatusLegend,
  WaterLevelSchematic,
} from "@/components/molecules";
import type { ReactNode } from "react";
import { HeroCard } from "./HeroCard";
import "./TelemetryDashboard.scss";

export function TelemetryDashboard({
  snapshot,
  tiles,
  children,
}: {
  snapshot: TankTelemetryDto;
  tiles?: ReactNode;
  children?: ReactNode;
}) {
  const t = useT();
  const levels = waterLevelSchematic(snapshot.water_level, snapshot.floats, t);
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
    <>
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

      {snapshot.system_mode === "normal" ? null : (
        <Alert variant="warning" title={t("cards.system.title")}>
          {snapshot.system_mode}
        </Alert>
      )}

      <HeroCard card={temperatureCard(snapshot, t)} aside={<StatusLegend />} />

      <MetricGrid>
        <div className="dashboard-lead">
          <MetricCard
            title={levels.title}
            status={levels.status}
            statusLabel={levels.statusLabel}
          >
            <WaterLevelSchematic data={levels} labels={t} />
          </MetricCard>
        </div>

        {children ? <div className="dashboard-lead">{children}</div> : null}

        {cards.map((card) => (
          <MetricCard
            key={card.title}
            title={card.title}
            status={card.status}
            statusLabel={card.statusLabel}
            metrics={card.metrics}
            dotOnly
          />
        ))}

        {tiles}
      </MetricGrid>
    </>
  );
}
