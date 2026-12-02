import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  readAllNotifications,
  readNotificationInbox,
  setNotificationStatus,
  type NotificationStatus,
} from "./notification-inbox";

const REFRESH_MS = 30_000;
const inboxKey = (base: string) => ["iron-vox", "inbox", base] as const;

export function useNotificationInbox(base: string, options: { enabled: boolean } = { enabled: true }) {
  return useQuery({
    queryKey: inboxKey(base),
    queryFn: ({ signal }) => readNotificationInbox(base, signal),
    refetchInterval: REFRESH_MS,
    retry: false,
    enabled: options.enabled,
  });
}

export function useNotificationActions(base: string, token: string) {
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: inboxKey(base) });
  const mark = useMutation({
    mutationFn: ({ id, status }: { id: number; status: NotificationStatus }) =>
      setNotificationStatus(base, id, status, token),
    onSettled: refresh,
  });
  const readAll = useMutation({
    mutationFn: () => readAllNotifications(base, token),
    onSettled: refresh,
  });
  return { mark, readAll };
}
