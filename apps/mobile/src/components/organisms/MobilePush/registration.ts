import {
  MissingIronVoxTokenError,
  updatePushSubscription,
} from "@aquarium/api-client";
import Constants from "expo-constants";
import * as Notifications from "expo-notifications";
import { AndroidImportance } from "expo-notifications";
import * as SecureStore from "expo-secure-store";
import { Platform } from "react-native";
import { z } from "zod";

export const stack = process.env.EXPO_PUBLIC_IRON_VOX_URL?.replace(/\/+$/, "");
const storageKey = "iron-vox.push-token";

const storedRegistration = z.object({
  stack: z.string(),
  token: z.string(),
  stale: z.string().array().default([]),
});

type StoredRegistration = z.infer<typeof storedRegistration>;

async function readRecord(): Promise<StoredRegistration | null> {
  const saved = await SecureStore.getItemAsync(storageKey);
  if (!saved) return null;
  try {
    const record = storedRegistration.parse(JSON.parse(saved));
    return record.stack === stack ? record : null;
  } catch {
    return null;
  }
}

function writeRecord(record: StoredRegistration): Promise<void> {
  return SecureStore.setItemAsync(storageKey, JSON.stringify(record));
}

async function removeTokens(
  base: string,
  ironVoxToken: string,
  tokens: string[],
): Promise<string[]> {
  const failed: string[] = [];
  for (const token of tokens) {
    try {
      await updatePushSubscription(
        base,
        ironVoxToken,
        { channel: "mobile_push", token },
        "DELETE",
      );
    } catch {
      failed.push(token);
    }
  }
  return failed;
}

export async function readRegistration(): Promise<string | null> {
  return (await readRecord())?.token ?? null;
}

export async function registerPhone(
  ironVoxToken: string | undefined,
): Promise<void> {
  if (!stack) throw new Error("Missing stack URL");
  if (!ironVoxToken) throw new MissingIronVoxTokenError();
  const previous = await readRecord();
  if (Platform.OS === "android") {
    await Notifications.setNotificationChannelAsync("aquarium", {
      name: "Iron Vox",
      importance: AndroidImportance.HIGH,
    });
  }
  const permission = await Notifications.requestPermissionsAsync();
  if (!permission.granted) throw new Error("Permission denied");
  const projectId =
    Constants.easConfig?.projectId ??
    Constants.expoConfig?.extra?.eas?.projectId ??
    process.env.EXPO_PUBLIC_EAS_PROJECT_ID;
  if (!projectId) throw new Error("Missing EAS project ID");
  const { data: token } = await Notifications.getExpoPushTokenAsync({
    projectId,
  });
  await updatePushSubscription(
    stack,
    ironVoxToken,
    { channel: "mobile_push", token },
    "PUT",
  );
  const outdated = previous
    ? [...new Set([previous.token, ...previous.stale])].filter(
        (old) => old !== token,
      )
    : [];
  await writeRecord({ stack, token, stale: outdated });
  if (outdated.length > 0) {
    const stale = await removeTokens(stack, ironVoxToken, outdated);
    await writeRecord({ stack, token, stale });
  }
}

export async function unregisterPhone(
  ironVoxToken: string | undefined,
): Promise<void> {
  if (!ironVoxToken) throw new MissingIronVoxTokenError();
  const record = await readRecord();
  if (!stack || !record) throw new Error("This phone is not registered");
  const failed = await removeTokens(stack, ironVoxToken, [
    record.token,
    ...record.stale,
  ]);
  if (failed.length > 0) throw new Error("Could not unregister this phone");
  await SecureStore.deleteItemAsync(storageKey);
}
