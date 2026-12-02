import { NotificationSaveError, useNotificationActions, useNotificationInbox } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { notificationTime, notificationTitle } from "@aquarium/view-model";
import { Alert, Button, Card } from "@/components/atoms";
import "./NotificationInbox.scss";

export function NotificationInbox({ token }: { token: string }) {
  const t = useT();
  const inbox = useNotificationInbox("");
  const { mark, readAll } = useNotificationActions("", token);
  const busy = !token || mark.isPending || readAll.isPending;
  const failure = mark.error ?? readAll.error;

  return (
    <Card variant="outlined" padding="md" width="full" className="inbox">
      <header className="inbox__header">
        <h3>{t("notifications.inbox.title")}</h3>
        <Button type="button" size="sm" variant="outline" disabled={busy || !inbox.data?.unread} onClick={() => readAll.mutate()}>
          {t("notifications.inbox.markAll")}
        </Button>
      </header>
      {inbox.isPending && <p role="status">{t("notifications.inbox.loading")}</p>}
      {inbox.isError && <Alert variant="warning">{t("notifications.inbox.loadFailed")}</Alert>}
      {inbox.data?.items.length === 0 && <p>{t("notifications.inbox.empty")}</p>}
      <ul className="inbox__list">
        {inbox.data?.items.map((entry) => (
          <li key={entry.id} className={`inbox__item inbox__item--${entry.status}`}>
            <div>
              <p className="inbox__title">{notificationTitle(entry, t)}</p>
              <p className="inbox__time">{notificationTime(entry)} · {t(`notifications.status.${entry.status}`)}</p>
            </div>
            <div className="inbox__actions">
              {entry.status === "unread" && (
                <Button type="button" size="sm" disabled={busy} onClick={() => mark.mutate({ id: entry.id, status: "read" })}>
                  {t("notifications.inbox.markRead")}
                </Button>
              )}
              <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={() => mark.mutate({ id: entry.id, status: "archived" })}>
                {t("notifications.inbox.archive")}
              </Button>
            </div>
          </li>
        ))}
      </ul>
      {!token && <p>{t("notifications.needToken")}</p>}
      {failure && (
        <Alert variant="danger">
          {t(failure instanceof NotificationSaveError && failure.status === 401 ? "notifications.tokenRejected" : "notifications.saveFailed")}
        </Alert>
      )}
    </Card>
  );
}
