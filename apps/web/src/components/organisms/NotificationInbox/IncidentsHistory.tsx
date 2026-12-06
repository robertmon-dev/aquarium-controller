import type { IncidentDto, IncidentStatus } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import {
  filterBySeverity,
  groupByDay,
  useNowS,
  type SeverityFilter,
} from "@aquarium/view-model";
import { useId, useState } from "react";
import { SegmentedControl } from "@/components/atoms";
import { IncidentRow } from "./IncidentRow";

export function IncidentsHistory({
  incidents,
  busy,
  onMark,
}: {
  incidents: IncidentDto[];
  busy: boolean;
  onMark: (id: number, status: IncidentStatus) => void;
}) {
  const t = useT();
  const nowS = useNowS(60_000);
  const headingId = useId();
  const [filter, setFilter] = useState<SeverityFilter>("all");
  const days = groupByDay(filterBySeverity(incidents, filter), new Date(nowS * 1000), t);

  return (
    <section className="incidents__section" aria-labelledby={headingId}>
      <header className="incidents__history-header">
        <h4 id={headingId} className="incidents__heading">
          {t("notifications.incidents.history")}
        </h4>
        <SegmentedControl
          size="sm"
          segments={[
            { value: "all", label: t("notifications.incidents.filters.all") },
            { value: "critical", label: t("notifications.incidents.filters.critical") },
            { value: "warning", label: t("notifications.incidents.filters.warning") },
          ]}
          selected={filter}
          onSelect={setFilter}
          ariaLabel={t("notifications.incidents.filter")}
        />
      </header>
      {days.length === 0 ? (
        <p className="incidents__empty">{t("notifications.incidents.empty")}</p>
      ) : (
        days.map((day) => (
          <div key={day.key} className="incidents__day">
            <h5 className="incidents__day-label">{day.label}</h5>
            <ul className="incidents__list">
              {day.incidents.map((incident) => (
                <IncidentRow
                  key={incident.id}
                  incident={incident}
                  busy={busy}
                  onMark={(status) => onMark(incident.id, status)}
                />
              ))}
            </ul>
          </div>
        ))
      )}
    </section>
  );
}
