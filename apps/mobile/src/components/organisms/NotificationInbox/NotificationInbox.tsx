import {
  notificationFailure,
  useIncidentActions,
  useIncidents,
} from "@aquarium/api-client";
import { colors, screenStyles, spacing } from "@aquarium/theme";
import Ionicons from "@expo/vector-icons/Ionicons";
import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { Alert, Button, Card, TextDisplay } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";
import { IncidentsActive } from "./IncidentsActive";
import { IncidentsHistory } from "./IncidentsHistory";

const actionFailure = {
  missingToken: "notifications.ironVoxTokenMissing",
  rejected: "notifications.tokenRejected",
  failed: "notifications.incidents.actionFailed",
} as const;

export const NotificationInbox = ({
  base,
  ironVoxToken,
}: {
  base: string;
  ironVoxToken: string | undefined;
}): ReactNode => {
  const t = useT();
  const incidents = useIncidents(base);
  const { mark, readAll } = useIncidentActions(base, ironVoxToken);
  const busy = !ironVoxToken || mark.isPending || readAll.isPending;
  const failure = mark.error ?? readAll.error;

  const resetActions = (): void => {
    mark.reset();
    readAll.reset();
  };

  return (
    <Card variant="outlined" padding="md" width="full">
      <View style={{ gap: spacing.md }}>
        <View style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center" }}>
          <TextDisplay label={t("notifications.incidents.title")}>{""}</TextDisplay>
          <Button
            size="sm"
            variant="ghost"
            isIcon
            disabled={busy || !incidents.data?.unread}
            accessibilityLabel={t("notifications.incidents.markAll")}
            onPress={() => {
              resetActions();
              readAll.mutate();
            }}
          >
            <Ionicons name="checkmark-done" size={20} color={colors.textMain} />
          </Button>
        </View>
        {incidents.isError && (
          <Alert variant="warning">{t("notifications.incidents.loadFailed")}</Alert>
        )}
        {!ironVoxToken ? (
          <Alert variant="info">{t("notifications.ironVoxTokenMissing")}</Alert>
        ) : null}
        {failure ? (
          <Alert variant="danger">{t(actionFailure[notificationFailure(failure)])}</Alert>
        ) : null}
        {incidents.isPending ? (
          <Text style={screenStyles.mutedText}>{t("notifications.incidents.loading")}</Text>
        ) : null}
        {incidents.data ? (
          <>
            <IncidentsActive incidents={incidents.data.active} />
            <IncidentsHistory
              incidents={incidents.data.history}
              busy={busy}
              onMark={(id, status) => {
                resetActions();
                mark.mutate({ id, status });
              }}
            />
          </>
        ) : null}
      </View>
    </Card>
  );
};
