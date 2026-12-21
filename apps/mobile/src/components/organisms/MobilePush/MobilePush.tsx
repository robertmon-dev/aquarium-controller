import {
  notificationFailure,
  type NotificationFailure,
} from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import { useEffect, useState, type ReactNode } from "react";
import { Platform, View } from "react-native";
import { Alert, Button, Card, TextDisplay } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";
import { MobilePushPreferences } from "./MobilePushPreferences";
import {
  readRegistration,
  registerPhone,
  stack,
  unregisterPhone,
} from "./registration";

const subscriptionFailure = {
  missingToken: "notifications.ironVoxTokenMissing",
  rejected: "notifications.tokenRejected",
  failed: "notifications.subscriptionFailed",
} as const;

export const MobilePush = ({
  ironVoxToken,
}: {
  ironVoxToken: string | undefined;
}): ReactNode => {
  const t = useT();
  const [state, setState] = useState<
    "idle" | "pending" | "enabled" | "disabled" | NotificationFailure
  >("idle");
  const [registered, setRegistered] = useState(false);

  useEffect(() => {
    if (Platform.OS === "web") return;
    readRegistration().then(
      (token) => setRegistered(token !== null),
      (error: unknown) => setState(notificationFailure(error)),
    );
  }, []);

  const change = async (enable: boolean) => {
    setState("pending");
    try {
      await (enable
        ? registerPhone(ironVoxToken)
        : unregisterPhone(ironVoxToken));
      setRegistered(enable);
      setState(enable ? "enabled" : "disabled");
    } catch (error) {
      setState(notificationFailure(error));
    }
  };

  if (Platform.OS === "web") return null;

  const busy = !stack || !ironVoxToken || state === "pending";

  return (
    <Card variant="outlined" padding="md" width="full">
      <View style={{ gap: spacing.sm }}>
        <TextDisplay label={t("notifications.mobile_push")}>
          {stack
            ? t("notifications.title")
            : t("notifications.mobileUnavailable")}
        </TextDisplay>
        <Button disabled={busy} onPress={() => void change(true)}>
          {t("notifications.enableMobile")}
        </Button>
        <Button
          variant="outline"
          disabled={busy || !registered}
          onPress={() => void change(false)}
        >
          {t("notifications.disableMobile")}
        </Button>
        {state === "enabled" || state === "disabled" ? (
          <Alert variant="success">{t(`notifications.${state}`)}</Alert>
        ) : null}
        {state === "missingToken" ||
        state === "rejected" ||
        state === "failed" ? (
          <Alert variant="danger">{t(subscriptionFailure[state])}</Alert>
        ) : null}
        {stack && !ironVoxToken ? (
          <Alert variant="info">{t("notifications.ironVoxTokenMissing")}</Alert>
        ) : null}
        {stack ? (
          <MobilePushPreferences base={stack} ironVoxToken={ironVoxToken} />
        ) : null}
      </View>
    </Card>
  );
};
