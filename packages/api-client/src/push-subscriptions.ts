export type PushRegistration =
  | { channel: "mobile_push"; token: string }
  | { channel: "web_push"; endpoint: string; p256dh: string; auth: string };

export async function updatePushSubscription(
  base: string,
  bearer: string,
  registration: PushRegistration,
  method: "PUT" | "DELETE",
): Promise<void> {
  const response = await fetch(`${base}/iron-vox/push/subscriptions`, {
    method,
    redirect: "error",
    headers: { Authorization: `Bearer ${bearer}`, "Content-Type": "application/json" },
    body: JSON.stringify(registration),
  });
  if (!response.ok) throw new Error(`Subscription returned HTTP ${response.status}`);
}
