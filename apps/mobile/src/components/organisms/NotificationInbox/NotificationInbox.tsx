import { View } from "react-native";
import { useNotificationActions, useNotificationInbox } from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import { notificationTime, notificationTitle } from "@aquarium/view-model";
import { Alert, Button, Card, TextDisplay } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";
import type { ReactNode } from "react";

const SHOWN = 10;

export const NotificationInbox = ({ base, bearer }: { base: string; bearer: string }): ReactNode => {
  const t = useT();
  const inbox = useNotificationInbox(base);
  const { mark, readAll } = useNotificationActions(base, bearer);
  const busy = !bearer || mark.isPending || readAll.isPending;

  return (
    <Card variant="outlined" padding="md" width="full">
      <View style={{ gap: spacing.sm }}>
        <TextDisplay label={t("notifications.inbox.title")}>
          {inbox.data?.items.length === 0 ? t("notifications.inbox.empty") : ""}
        </TextDisplay>
        {inbox.isError && <Alert variant="warning">{t("notifications.inbox.loadFailed")}</Alert>}
        {inbox.data?.items.slice(0, SHOWN).map((entry) => (
          <View key={entry.id} style={{ gap: spacing.xxs }}>
            <TextDisplay label={`${notificationTime(entry)} · ${t(`notifications.status.${entry.status}`)}`}>
              {notificationTitle(entry, t)}
            </TextDisplay>
            {entry.status === "unread" && (
              <Button size="sm" variant="outline" disabled={busy} onPress={() => mark.mutate({ id: entry.id, status: "read" })}>
                {t("notifications.inbox.markRead")}
              </Button>
            )}
          </View>
        ))}
        {inbox.data?.unread ? (
          <Button size="sm" disabled={busy} onPress={() => readAll.mutate()}>{t("notifications.inbox.markAll")}</Button>
        ) : null}
        {(mark.isError || readAll.isError) && <Alert variant="danger">{t("notifications.saveFailed")}</Alert>}
      </View>
    </Card>
  );
};
