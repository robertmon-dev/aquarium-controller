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

export const MobilePush = ({ bearer }: { bearer: string }): ReactNode => {
  const t = useT();
  const [state, setState] = useState<
    "idle" | "pending" | "enabled" | "disabled" | "failed"
  >("idle");
  const [registered, setRegistered] = useState(false);

  useEffect(() => {
    if (Platform.OS === "web") return;
    readRegistration().then(
      (token) => setRegistered(token !== null),
      () => setState("failed"),
    );
  }, []);

  const change = async (enable: boolean) => {
    setState("pending");
    try {
      await (enable ? registerPhone(bearer) : unregisterPhone(bearer));
      setRegistered(enable);
      setState(enable ? "enabled" : "disabled");
    } catch {
      setState("failed");
    }
  };

  if (Platform.OS === "web") return null;

  const busy = !stack || !bearer || state === "pending";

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
        {state === "failed" ? (
          <Alert variant="danger">{t("notifications.subscriptionFailed")}</Alert>
        ) : null}
        {stack ? <MobilePushPreferences base={stack} bearer={bearer} /> : null}
      </View>
    </Card>
  );
};
