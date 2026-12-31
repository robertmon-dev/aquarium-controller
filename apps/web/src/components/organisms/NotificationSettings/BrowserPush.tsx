import { useEffect, useState } from "react";
import {
  MissingIronVoxTokenError,
  notificationFailure,
  updatePushSubscription,
  type PushRegistration,
} from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { Alert, SegmentedControl } from "@/components/atoms";
import { toast } from "react-toastify";

function serialize(sub: PushSubscription): PushRegistration {
  const { keys } = sub.toJSON();
  if (!keys?.p256dh || !keys.auth) throw new Error("Missing browser keys");
  return { channel: "web_push", endpoint: sub.endpoint, p256dh: keys.p256dh, auth: keys.auth };
}

async function serverKey() {
  const key = await fetch("/iron-vox/push/key");
  if (!key.ok) throw new Error(`Public key returned HTTP ${key.status}`);
  const encoded: string = await key.json();
  return Uint8Array.from(atob(encoded.replace(/-/g, "+").replace(/_/g, "/")), c => c.charCodeAt(0));
}

function madeWith(sub: PushSubscription, key: Uint8Array) {
  const used = sub.options.applicationServerKey;
  if (!used) return true;
  const bytes = new Uint8Array(used);
  return bytes.length === key.length && bytes.every((byte, index) => byte === key[index]);
}

function reason(error: unknown) {
  if (typeof error !== "object" || error === null) return String(error);
  const { name, message } = error as Partial<Error>;
  if (!message) return String(error);
  return !name || name === "Error" ? message : `${name}: ${message}`;
}

function supportsPush() {
  return window.isSecureContext && "PushManager" in window && "serviceWorker" in navigator && "Notification" in window;
}

type Step = "untouched" | "pending" | "done" | "failed" | "missingToken" | "rejected";

export function BrowserPush({
  ironVoxToken,
  available,
}: {
  ironVoxToken: string | undefined;
  available: boolean;
}) {
  const t = useT();
  const [{ step, registered, failure }, setStatus] = useState<{ step: Step; registered: boolean; failure?: string }>({ step: "untouched", registered: false });
  const supported = supportsPush();

  useEffect(() => {
    if (!supported) return;
    navigator.serviceWorker.getRegistration()
      .then((registration) => registration?.pushManager.getSubscription())
      .then((sub) => {
        if (sub) setStatus((current) => (current.step === "untouched" ? { ...current, registered: true } : current));
      })
      .catch((error: unknown) => setStatus((current) => ({ ...current, step: "failed", failure: reason(error) })));
  }, [supported]);

  if (!supported) return <p>{t("notifications.browserUnavailable")}</p>;

  async function change(enable: boolean) {
    setStatus((current) => ({ ...current, step: "pending" }));
    try {
      if (!ironVoxToken) throw new MissingIronVoxTokenError();
      if (enable && await Notification.requestPermission() !== "granted") throw new Error("Permission denied");
      if (enable) await navigator.serviceWorker.register("/push-sw.js");
      const registration = enable ? await navigator.serviceWorker.ready : await navigator.serviceWorker.getRegistration();
      const existing = await registration?.pushManager.getSubscription();
      if (enable && registration) {
        const key = await serverKey();
        let sub = existing;
        if (sub && !madeWith(sub, key)) {
          await updatePushSubscription("", ironVoxToken, serialize(sub), "DELETE");
          await sub.unsubscribe();
          setStatus((current) => ({ ...current, registered: false }));
          sub = null;
        }
        sub ??= await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
        await updatePushSubscription("", ironVoxToken, serialize(sub), "PUT");
      } else if (existing) {
        await updatePushSubscription("", ironVoxToken, serialize(existing), "DELETE");
        await existing.unsubscribe();
      }
      setStatus({ step: "done", registered: enable });
      if (enable) toast.success(t("notifications.enabled"));
      else toast.info(t("notifications.disabled"));
    } catch (error) {
      setStatus((current) => ({ ...current, step: notificationFailure(error), failure: reason(error) }));
    }
  }

  return (
    <>
      <div className="notification-settings__browser">
        <span>{t("notifications.thisBrowser")}</span>
        <SegmentedControl
          size="sm"
          ariaLabel={t("notifications.thisBrowser")}
          segments={[
            { value: "on", label: t("notifications.enableBrowser"), tone: "success" },
            { value: "off", label: t("notifications.disableBrowser"), tone: "danger" },
          ]}
          selected={registered ? "on" : "off"}
          disabled={!available || !ironVoxToken || step === "pending"}
          onSelect={(value) => void change(value === "on")}
        />
      </div>
      {step === "failed" && (
        <Alert variant="danger">
          {t("notifications.subscriptionFailed")}
          <code className="notification-settings__reason">{failure}</code>
        </Alert>
      )}
      {step === "missingToken" && <Alert variant="danger">{t("notifications.ironVoxTokenMissing")}</Alert>}
      {step === "rejected" && <Alert variant="danger">{t("notifications.tokenRejected")}</Alert>}
    </>
  );
}
