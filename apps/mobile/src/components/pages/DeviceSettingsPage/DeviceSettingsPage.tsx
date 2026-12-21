import {
  useTelemetry,
  type DeviceConfig,
  type Transport,
} from "@aquarium/api-client";
import { router } from "expo-router";
import { ScrollView } from "react-native";
import { LanguageSwitcher } from "@/components/molecules";
import {
  CalibrationPanel,
  Co2SettingsPanel,
  DeviceForm,
  DeviceInfo,
  MobilePush,
  NotificationInbox,
} from "@/components/organisms";
import { stack } from "@/components/organisms/MobilePush/registration";
import { screenStyles, spacing } from "@aquarium/theme";
import { isDebugMode } from "@aquarium/view-model";
import { useDevice } from "@/components/utility/app-providers";
import type { ReactNode } from "react";

export const DeviceSettingsPage = (): ReactNode => {
  const { device, transport, setDevice } = useDevice();

  return (
    <ScrollView
      style={screenStyles.page}
      contentContainerStyle={{ padding: spacing.sm, gap: spacing.md }}
    >
      <DeviceForm
        device={device}
        onConnected={async (next) => {
          await setDevice(next);
          router.replace("/");
        }}
      />

      {device && transport ? (
        <>
          <MobilePush ironVoxToken={device.ironVoxToken} />
          {stack ? (
            <NotificationInbox base={stack} ironVoxToken={device.ironVoxToken} />
          ) : null}
          <DeviceSettings device={device} transport={transport} />
        </>
      ) : null}

      <LanguageSwitcher />
    </ScrollView>
  );
};

const DeviceSettings = ({
  device,
  transport,
}: {
  device: DeviceConfig;
  transport: Transport;
}): ReactNode => {
  const telemetry = useTelemetry(transport);
  const debug = isDebugMode(telemetry.data);

  return (
    <>
      <DeviceInfo device={device} transport={transport} />
      <CalibrationPanel transport={transport} locked={debug} />
      {telemetry.data ? (
        <Co2SettingsPanel transport={transport} locked={debug} />
      ) : null}
    </>
  );
};
