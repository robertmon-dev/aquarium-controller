import { useState } from "react";
import { Platform, View } from "react-native";
import Constants from "expo-constants";
import * as SecureStore from "expo-secure-store";
import * as Notifications from "expo-notifications";
import { updatePushSubscription } from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import { useT } from "@aquarium/i18n/use-locale";
import { Alert, Button, Card, TextDisplay } from "@/components/atoms";

const stack = process.env.EXPO_PUBLIC_IRON_VOX_URL?.replace(/\/+$/, "");
const storageKey = "iron-vox.push-token";

async function registerPhone(bearer: string, enable: boolean) {
  if (!stack) throw new Error("Missing stack URL");
  const saved = await SecureStore.getItemAsync(storageKey);
  const old = saved ? JSON.parse(saved) as { stack: string; token: string } : null;
  const previous = old?.stack === stack ? old.token : null;
  if (enable) {
    if (Platform.OS === "android") {
      await Notifications.setNotificationChannelAsync("aquarium", {
        name: "Iron Vox", importance: Notifications.AndroidImportance.HIGH,
      });
    }
    const permission = await Notifications.requestPermissionsAsync();
    if (!permission.granted) throw new Error("Permission denied");
    const projectId = Constants.easConfig?.projectId ?? Constants.expoConfig?.extra?.eas?.projectId ?? process.env.EXPO_PUBLIC_EAS_PROJECT_ID;
    if (!projectId) throw new Error("Missing EAS project ID");
    const { data: token } = await Notifications.getExpoPushTokenAsync({ projectId });
    await updatePushSubscription(stack, bearer, { channel: "mobile_push", token }, "PUT");
    if (previous && previous !== token) {
      await updatePushSubscription(stack, bearer, { channel: "mobile_push", token: previous }, "DELETE");
    }
    await SecureStore.setItemAsync(storageKey, JSON.stringify({ stack, token }));
  } else if (previous) {
    await updatePushSubscription(stack, bearer, { channel: "mobile_push", token: previous }, "DELETE");
    await SecureStore.deleteItemAsync(storageKey);
  }
}

export function MobilePush({ bearer }: { bearer: string }) {
  const t = useT();
  const [state, setState] = useState<"idle" | "pending" | "enabled" | "disabled" | "failed">("idle");
  async function change(enable: boolean) {
    setState("pending");
    try {
      await registerPhone(bearer, enable);
      setState(enable ? "enabled" : "disabled");
    } catch { setState("failed"); }
  }

  if (Platform.OS === "web") return null;
  return (
    <Card variant="outlined" padding="md" width="full">
      <View style={{ gap: spacing.sm }}>
        <TextDisplay label={t("notifications.mobile_push")}>
          {stack ? t("notifications.title") : t("notifications.mobileUnavailable")}
        </TextDisplay>
        <Button disabled={!stack || state === "pending"} onPress={() => void change(true)}>{t("notifications.enableMobile")}</Button>
        <Button variant="outline" disabled={!stack || state === "pending"} onPress={() => void change(false)}>{t("notifications.disableMobile")}</Button>
        {(state === "enabled" || state === "disabled") && <Alert variant="success">{t(`notifications.${state}`)}</Alert>}
        {state === "failed" && <Alert variant="danger">{t("notifications.subscriptionFailed")}</Alert>}
      </View>
    </Card>
  );
}
