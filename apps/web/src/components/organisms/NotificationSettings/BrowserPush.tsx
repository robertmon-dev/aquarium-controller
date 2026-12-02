import { useState } from "react";
import { updatePushSubscription, type PushRegistration } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { Alert, Button } from "@/components/atoms";

function serialize(sub: PushSubscription): PushRegistration {
  const { keys } = sub.toJSON();
  if (!keys?.p256dh || !keys.auth) throw new Error("Missing browser keys");
  return { channel: "web_push", endpoint: sub.endpoint, p256dh: keys.p256dh, auth: keys.auth };
}

export function BrowserPush({ token }: { token: string }) {
  const t = useT();
  const [state, setState] = useState<"idle" | "pending" | "enabled" | "disabled" | "failed">("idle");
  if (!window.isSecureContext || !("PushManager" in window) || !("serviceWorker" in navigator) || !("Notification" in window)) {
    return <p>{t("notifications.browserUnavailable")}</p>;
  }

  async function change(enable: boolean) {
    setState("pending");
    try {
      if (enable && await Notification.requestPermission() !== "granted") throw new Error("Permission denied");
      if (enable) await navigator.serviceWorker.register("/push-sw.js");
      const registration = enable ? await navigator.serviceWorker.ready : await navigator.serviceWorker.getRegistration();
      const existing = await registration?.pushManager.getSubscription();
      if (enable && registration) {
        let sub = existing;
        if (!sub) {
          const key = await fetch("/iron-vox/push/key");
          if (!key.ok) throw new Error("Missing public key");
          const encoded: string = await key.json();
          const bytes = Uint8Array.from(atob(encoded.replace(/-/g, "+").replace(/_/g, "/")), c => c.charCodeAt(0));
          sub = await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: bytes });
        }
        await updatePushSubscription("", token, serialize(sub), "PUT");
      } else if (existing) {
        await updatePushSubscription("", token, serialize(existing), "DELETE");
        await existing.unsubscribe();
      }
      setState(enable ? "enabled" : "disabled");
    } catch {
      setState("failed");
    }
  }

  return (
    <>
      <div className="notification-settings__actions">
        <Button type="button" disabled={!token || state === "pending"} onClick={() => void change(true)}>{t("notifications.enableBrowser")}</Button>
        <Button type="button" variant="outline" disabled={!token || state === "pending"} onClick={() => void change(false)}>{t("notifications.disableBrowser")}</Button>
      </div>
      {(state === "enabled" || state === "disabled") && <p role="status">{t(`notifications.${state}`)}</p>}
      {state === "failed" && <Alert variant="danger">{t("notifications.subscriptionFailed")}</Alert>}
    </>
  );
}
