import type { IncidentDto, IncidentStatus } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { historyDetail, incidentTitle } from "@aquarium/view-model";
import { Archive, Check, CircleCheck, Stethoscope } from "lucide-react";
import { IconAction } from "./IconAction";
import { useDiagnostics } from "./use-diagnostics";

export function IncidentRow({
  incident,
  busy,
  onMark,
}: {
  incident: IncidentDto;
  busy: boolean;
  onMark: (status: IncidentStatus) => void;
}) {
  const t = useT();
  const diagnose = useDiagnostics()(incident.kind);
  const unread = incident.status === "unread";

  return (
    <li className={`incident incident--history${unread ? " incident--unread" : ""}`}>
      <span
        className="incident__dot"
        {...(unread
          ? { role: "img", "aria-label": t("notifications.incidents.unread") }
          : { "aria-hidden": true })}
      />
      <CircleCheck size={16} className="incident__ended" aria-hidden="true" />
      <div className="incident__body">
        <p className="incident__title">{incidentTitle(incident, t)}</p>
        <p className="incident__detail">{historyDetail(incident, t)}</p>
      </div>
      <div
        className="incident__actions"
        role="group"
        aria-label={t("notifications.incidents.actions")}
      >
        {unread ? (
          <IconAction
            label={t("notifications.incidents.markRead")}
            disabled={busy}
            onClick={() => onMark("read")}
          >
            <Check size={16} />
          </IconAction>
        ) : null}
        <IconAction
          label={t("notifications.incidents.archive")}
          disabled={busy}
          onClick={() => onMark("archived")}
        >
          <Archive size={16} />
        </IconAction>
        {diagnose ? (
          <IconAction label={t("notifications.incidents.diagnostics")} onClick={diagnose}>
            <Stethoscope size={16} />
          </IconAction>
        ) : null}
      </div>
    </li>
  );
}
