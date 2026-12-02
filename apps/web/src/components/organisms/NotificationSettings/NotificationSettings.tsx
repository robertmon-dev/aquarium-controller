import {
  NotificationSaveError,
  readNotificationPreferences,
  setNotificationPreference,
  type NotificationPreferenceDto,
} from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Alert, Button, Card } from "@/components/atoms";
import "./NotificationSettings.scss";

const queryKey = ["iron-vox", "notification-preferences"] as const;

export function NotificationSettings({ token }: { token: string }) {
  const t = useT();
  const client = useQueryClient();
  const settings = useQuery({
    queryKey,
    queryFn: ({ signal }) => readNotificationPreferences(signal),
    retry: false,
  });
  const save = useMutation({
    mutationFn: (change: NotificationPreferenceDto) => setNotificationPreference(change, token),
    onMutate: () => client.cancelQueries({ queryKey }),
    onSuccess: (saved) => {
      client.setQueryData<NotificationPreferenceDto[]>(queryKey, (previous) =>
        previous?.map((row) => row.kind === saved.kind && row.channel === saved.channel ? saved : row),
      );
    },
    onSettled: () => client.invalidateQueries({ queryKey }),
  });

  return (
    <Card variant="outlined" padding="md" width="full" className="notification-settings">
      <h3>{t("notifications.title")}</h3>
      {settings.isPending && <p role="status">{t("notifications.loading")}</p>}
      {settings.isError && (
        <Alert variant="warning" action={
          <Button type="button" onClick={() => void settings.refetch()}>{t("notifications.retry")}</Button>
        }>{t("notifications.loadFailed")}</Alert>
      )}
      {settings.data?.map((row) => (
        <label key={`${row.channel}-${row.kind}`}>
          <input type="checkbox" checked={row.enabled}
            disabled={!token || save.isPending || settings.isError}
            onChange={(event) => save.mutate({ ...row, enabled: event.target.checked })}
          />
          {t(`notifications.${row.kind}`)}
        </label>
      ))}
      {!token && <p>{t("notifications.needToken")}</p>}
      {save.isPending && <p role="status">{t("notifications.saving")}</p>}
      {save.isSuccess && <p role="status">{t("notifications.saved")}</p>}
      {save.isError && (
        <Alert variant="danger">{t(save.error instanceof NotificationSaveError && save.error.status === 401
          ? "notifications.tokenRejected" : "notifications.saveFailed")}</Alert>
      )}
    </Card>
  );
}
