import type { IncidentDto } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { activeDetail, incidentTitle, lastingSince, useNowS } from "@aquarium/view-model";
import { useId } from "react";
import { Button } from "@/components/atoms";
import { SeverityIcon } from "./SeverityIcon";
import { useDiagnostics } from "./use-diagnostics";

export function IncidentsActive({ incidents }: { incidents: IncidentDto[] }) {
  const t = useT();
  const nowS = useNowS(30_000);
  const diagnosticsFor = useDiagnostics();
  const headingId = useId();

  return (
    <section className="incidents__section" aria-labelledby={headingId}>
      <h4 id={headingId} className="incidents__heading">
        {t("notifications.incidents.active")}
      </h4>
      {incidents.length === 0 ? (
        <p className="incidents__empty">{t("notifications.incidents.noneActive")}</p>
      ) : (
        <ul className="incidents__list">
          {incidents.map((incident) => {
            const detail = activeDetail(incident, t);
            const diagnose = diagnosticsFor(incident.kind);
            return (
              <li key={incident.id} className={`incident incident--${incident.severity}`}>
                <SeverityIcon severity={incident.severity} />
                <div className="incident__body">
                  <p className="incident__title">{incidentTitle(incident, t)}</p>
                  {detail ? <p className="incident__detail">{detail}</p> : null}
                </div>
                <div className="incident__side">
                  <span className="incident__lasting">
                    {t("notifications.incidents.lasting", {
                      duration: lastingSince(incident, nowS),
                    })}
                  </span>
                  {diagnose ? (
                    <Button type="button" size="sm" variant="outline" onClick={diagnose}>
                      {t("notifications.incidents.diagnostics")}
                    </Button>
                  ) : null}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
