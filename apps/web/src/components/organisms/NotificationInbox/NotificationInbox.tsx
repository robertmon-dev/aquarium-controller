import { NotificationSaveError, useIncidentActions, useIncidents } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { CheckCheck } from "lucide-react";
import { Alert, Card } from "@/components/atoms";
import { IconAction } from "./IconAction";
import { IncidentsActive } from "./IncidentsActive";
import { IncidentsHistory } from "./IncidentsHistory";
import "./NotificationInbox.scss";

export function NotificationInbox({ token }: { token: string }) {
  const t = useT();
  const incidents = useIncidents("");
  const { mark, readAll } = useIncidentActions("", token);
  const busy = !token || mark.isPending || readAll.isPending;
  const failure = mark.error ?? readAll.error;

  const start = (action: () => void) => {
    mark.reset();
    readAll.reset();
    action();
  };

  return (
    <Card variant="outlined" padding="md" width="full" className="incidents">
      <header className="incidents__header">
        <h3>{t("notifications.incidents.title")}</h3>
        <div className="incidents__actions">
          <IconAction
            label={t("notifications.incidents.markAll")}
            disabled={busy || !incidents.data?.unread}
            onClick={() => start(() => readAll.mutate())}
          >
            <CheckCheck size={18} />
          </IconAction>
        </div>
      </header>
      {incidents.isPending && <p role="status">{t("notifications.incidents.loading")}</p>}
      {incidents.isError && (
        <Alert variant="warning">{t("notifications.incidents.loadFailed")}</Alert>
      )}
      {incidents.data ? (
        <>
          <IncidentsActive incidents={incidents.data.active} />
          <IncidentsHistory
            incidents={incidents.data.history}
            busy={busy}
            onMark={(id, status) => start(() => mark.mutate({ id, status }))}
          />
        </>
      ) : null}
      {!token && <p>{t("notifications.needToken")}</p>}
      {failure && (
        <Alert variant="danger">
          {t(
            failure instanceof NotificationSaveError && failure.status === 401
              ? "notifications.tokenRejected"
              : "notifications.incidents.actionFailed",
          )}
        </Alert>
      )}
    </Card>
  );
}
