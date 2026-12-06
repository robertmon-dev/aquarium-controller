import type { IncidentSeverity } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { Info, OctagonAlert, TriangleAlert } from "lucide-react";

const ICONS = { critical: OctagonAlert, warning: TriangleAlert, info: Info } as const;

export function SeverityIcon({ severity }: { severity: IncidentSeverity }) {
  const t = useT();
  const Icon = ICONS[severity];
  return (
    <span className={`incident__severity incident__severity--${severity}`}>
      <Icon
        size={18}
        role="img"
        aria-label={t(`notifications.incidents.severity.${severity}`)}
      />
    </span>
  );
}
