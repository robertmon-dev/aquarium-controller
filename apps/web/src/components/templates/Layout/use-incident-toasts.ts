import type { IncidentKind, IncidentSeverity, IncidentsDto } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { incidentTitle } from "@aquarium/view-model";
import { useEffect, useRef } from "react";
import { toast, type TypeOptions } from "react-toastify";

const TONES: Record<IncidentSeverity, TypeOptions> = {
  critical: "error",
  warning: "warning",
  info: "info",
};

const STICKY_KINDS = new Set<IncidentKind>(["leak", "flood_lockout"]);

export function useIncidentToasts(incidents: IncidentsDto | undefined) {
  const t = useT();
  const known = useRef<Map<number, boolean> | null>(null);

  useEffect(() => {
    if (!incidents) return;
    const all = [...incidents.active, ...incidents.history];
    const previous = known.current;
    known.current = new Map(all.map((incident) => [incident.id, incident.ended_at_epoch_s !== null]));
    if (previous === null) return;
    for (const incident of [...all].reverse()) {
      const wasEnded = previous.get(incident.id);
      const ended = incident.ended_at_epoch_s !== null;
      const title = incidentTitle(incident, t);
      if (wasEnded === undefined && !ended && incident.status === "unread") {
        toast(title, {
          type: TONES[incident.severity],
          toastId: `incident-${incident.id}`,
          ...(STICKY_KINDS.has(incident.kind) ? { autoClose: false as const } : {}),
        });
      } else if (wasEnded === false && ended) {
        toast.dismiss(`incident-${incident.id}`);
        toast(t("notifications.incidents.resolved", { title }), {
          type: "success",
          toastId: `incident-${incident.id}-ended`,
        });
      }
    }
  }, [incidents, t]);
}
