import {
  notificationFailure,
  readNotificationPreferences,
  setNotificationPreference,
  type NotificationPreferenceDto,
  type NotificationPreferenceRow,
} from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { Switch, View } from "react-native";
import { Alert, Button, TextDisplay } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";

const saveFailure = {
  missingToken: "notifications.ironVoxTokenMissing",
  rejected: "notifications.tokenRejected",
  failed: "notifications.saveFailed",
} as const;

export const MobilePushPreferences = ({
  base,
  ironVoxToken,
}: {
  base: string;
  ironVoxToken: string | undefined;
}): ReactNode => {
  const t = useT();
  const client = useQueryClient();
  const queryKey = ["iron-vox", "notification-preferences", base] as const;
  const settings = useQuery({
    queryKey,
    queryFn: ({ signal }) => readNotificationPreferences(base, signal),
    retry: false,
  });
  const save = useMutation({
    mutationFn: (change: NotificationPreferenceDto) =>
      setNotificationPreference(base, change, ironVoxToken),
    onMutate: () => client.cancelQueries({ queryKey }),
    onSuccess: (saved) => {
      client.setQueryData<NotificationPreferenceRow[]>(queryKey, (previous) =>
        previous?.map((row) =>
          row.kind === saved.kind && row.channel === saved.channel
            ? { ...row, ...saved }
            : row,
        ),
      );
    },
    onSettled: () => client.invalidateQueries({ queryKey }),
  });
  const rows =
    settings.data?.filter((row) => row.channel === "mobile_push") ?? [];

  if (settings.isError) {
    return (
      <Alert
        variant="warning"
        action={
          <Button size="sm" onPress={() => void settings.refetch()}>
            {t("notifications.retry")}
          </Button>
        }
      >
        {t("notifications.loadFailed")}
      </Alert>
    );
  }

  return (
    <View style={{ gap: spacing.sm }}>
      {rows.some((row) => !row.available) ? (
        <Alert variant="warning">{t("notifications.noWorker")}</Alert>
      ) : null}
      {rows.map((row) => (
        <View
          key={row.kind}
          style={{
            flexDirection: "row",
            justifyContent: "space-between",
            alignItems: "center",
            gap: spacing.sm,
          }}
        >
          <TextDisplay style={{ flex: 1 }}>
            {t(`notifications.${row.kind}`)}
          </TextDisplay>
          <Switch
            accessibilityLabel={t(`notifications.${row.kind}`)}
            value={row.enabled}
            disabled={!row.available || !ironVoxToken || save.isPending}
            onValueChange={(enabled) => save.mutate({ ...row, enabled })}
          />
        </View>
      ))}
      {save.isError ? (
        <Alert variant="danger">{t(saveFailure[notificationFailure(save.error)])}</Alert>
      ) : null}
    </View>
  );
};
