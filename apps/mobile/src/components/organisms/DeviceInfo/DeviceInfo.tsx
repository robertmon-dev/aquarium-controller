import {
  useHealth,
  type DeviceConfig,
  type Transport,
} from "@aquarium/api-client";
import { formatDuration, formatHeap, formatStack, formatRssi } from "@aquarium/view-model";
import { MetricCard } from "@/components/molecules";
import { useT } from "@/i18n/use-locale";
import type { ReactNode } from "react";

export const DeviceInfo = ({
  device,
  transport,
}: {
  device: DeviceConfig;
  transport: Transport;
}): ReactNode => {
  const t = useT();
  const { data, error, isPending } = useHealth(transport);

  return (
    <MetricCard
      title={t("deviceInfo.title")}
      status={error ? "degraded" : isPending ? "off" : "ok"}
      statusLabel={
        error
          ? t("deviceInfo.offline")
          : isPending
            ? t("deviceInfo.checking")
            : t("deviceInfo.connected")
      }
      metrics={[
        {
          label: t("deviceInfo.address"),
          value: `${device.host}:${device.port}`,
        },
        ...(data
          ? [
              {
                label: t("cards.system.wifi"),
                value: formatRssi(data.wifi_rssi_dbm),
              },
              {
                label: t("cards.system.freeHeap"),
                value: formatHeap(data.free_heap_kb),
              },
              {
                label: t("cards.system.freeStack"),
                value: formatStack(data.min_free_stack_kb),
              },
              {
                label: t("cards.system.uptime"),
                value: formatDuration(data.uptime_seconds),
              },
            ]
          : []),
      ]}
    />
  );
};
