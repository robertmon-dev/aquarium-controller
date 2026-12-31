import { NotificationInbox } from "@/components/organisms/NotificationInbox/NotificationInbox";
import { useDevice } from "@/providers/AppProviders";

export function Notifications() {
  const { device } = useDevice();
  return <NotificationInbox ironVoxToken={device?.ironVoxToken} />;
}
