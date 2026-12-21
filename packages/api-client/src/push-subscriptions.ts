import { NotificationSaveError } from "./notification-preferences";
import { signedStackWrite } from "./stack-writes";

export type PushRegistration =
  | { channel: "mobile_push"; token: string }
  | { channel: "web_push"; endpoint: string; p256dh: string; auth: string };

export async function updatePushSubscription(
  base: string,
  ironVoxToken: string | undefined,
  registration: PushRegistration,
  method: "PUT" | "DELETE",
): Promise<void> {
  const response = await signedStackWrite(
    base,
    ironVoxToken,
    method,
    "/iron-vox/push/subscriptions",
    JSON.stringify(registration),
  );
  if (!response.ok) throw await NotificationSaveError.from(response);
}
