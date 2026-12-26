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
import { Fragment, type ReactNode } from "react";
import { planDashboardGrid } from "./grid-plan";
import { HeroCard } from "./HeroCard";
import { useGridColumns } from "./use-grid-columns";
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
  const [gridRef, columns] = useGridColumns<HTMLDivElement>();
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
  const smalls: ReactNode[] = cards.map((card) => (
    <MetricCard
      key={card.title}
      title={card.title}
      status={card.status}
      statusLabel={card.statusLabel}
      metrics={card.metrics}
      dotOnly
    />
  ));
  if (tiles) smalls.push(<Fragment key="tiles">{tiles}</Fragment>);
  const plan =
    columns === null
      ? null
      : planDashboardGrid({ columns, smallCount: smalls.length, hasCo2: Boolean(children) });
  const stretch = plan?.stretch ?? null;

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

      <MetricGrid ref={gridRef}>
        <div className="dashboard-lead">
          <MetricCard
            title={levels.title}
            status={levels.status}
            statusLabel={levels.statusLabel}
          >
            <WaterLevelSchematic data={levels} labels={t} />
          </MetricCard>
        </div>

        {children ? (
          <div
            className="dashboard-lead"
            style={plan?.pinCo2 ? { gridColumn: "1 / span 2" } : undefined}
          >
            {children}
          </div>
        ) : null}

        {smalls.map((node, index) =>
          stretch?.index === index ? (
            <div
              key="stretch"
              className="dashboard-stretch"
              style={{ gridColumn: `span ${stretch.span}` }}
            >
              {node}
            </div>
          ) : (
            node
          ),
        )}
      </MetricGrid>
    </>
  );
}
