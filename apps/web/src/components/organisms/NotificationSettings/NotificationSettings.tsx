import {
  notificationFailure,
  readNotificationPreferences,
  setNotificationPreference,
  type NotificationPreferenceDto,
  type NotificationPreferenceRow,
} from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Alert, Button, Card } from "@/components/atoms";
import { BrowserPush } from "./BrowserPush";
import "./NotificationSettings.scss";

const queryKey = ["iron-vox", "notification-preferences"] as const;

const saveFailure = {
  missingToken: "notifications.ironVoxTokenMissing",
  rejected: "notifications.tokenRejected",
  failed: "notifications.saveFailed",
} as const;

export function NotificationSettings({ ironVoxToken }: { ironVoxToken: string | undefined }) {
  const t = useT();
  const client = useQueryClient();
  const settings = useQuery({
    queryKey,
    queryFn: ({ signal }) => readNotificationPreferences("", signal),
    retry: false,
  });
  const save = useMutation({
    mutationFn: (change: NotificationPreferenceDto) => setNotificationPreference("", change, ironVoxToken),
    onMutate: () => client.cancelQueries({ queryKey }),
    onSuccess: (saved) => {
      client.setQueryData<NotificationPreferenceRow[]>(queryKey, (previous) =>
        previous?.map((row) =>
          row.kind === saved.kind && row.channel === saved.channel ? { ...row, ...saved } : row,
        ),
      );
    },
    onSettled: () => client.invalidateQueries({ queryKey }),
  });

  return (
    <Card variant="outlined" padding="md" width="full" className="notification-settings">
      <h3>{t("notifications.title")}</h3>
      {save.isSuccess && <Alert variant="success">{t("notifications.saved")}</Alert>}
      {save.isError && (
        <Alert variant="danger">{t(saveFailure[notificationFailure(save.error)])}</Alert>
      )}
      {settings.isPending && <p role="status">{t("notifications.loading")}</p>}
      {settings.isError && (
        <Alert variant="warning" action={
          <Button type="button" onClick={() => void settings.refetch()}>{t("notifications.retry")}</Button>
        }>{t("notifications.loadFailed")}</Alert>
      )}
      <div className="notification-settings__channels">
        {(["email", "sms", "mobile_push", "web_push"] as const).map((channel) => {
          const rows = settings.data?.filter((row) => row.channel === channel);
          if (!rows?.length) return null;
          const available = rows.some((row) => row.available);
          return (
            <fieldset key={channel}>
              <legend>{t(`notifications.${channel}`)}</legend>
              {rows.map((row) => (
                <label key={row.kind}>
                  <input type="checkbox" checked={row.enabled}
                    disabled={!row.available || !ironVoxToken || save.isPending || settings.isError}
                    onChange={(event) => save.mutate({ ...row, enabled: event.target.checked })}
                  />
                  {t(`notifications.${row.kind}`)}
                </label>
              ))}
              {!available && <p className="notification-settings__note">{t("notifications.noWorker")}</p>}
              {channel === "web_push" && <BrowserPush ironVoxToken={ironVoxToken} available={available} />}
            </fieldset>
          );
        })}
      </div>
      {!ironVoxToken && (
        <p className="notification-settings__note">{t("notifications.ironVoxTokenMissing")}</p>
      )}
      {save.isPending && <p role="status">{t("notifications.saving")}</p>}
    </Card>
  );
}
