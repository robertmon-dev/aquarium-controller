import { NotificationSettings } from "@/components/organisms/NotificationSettings/NotificationSettings";
import { useNavigate } from "react-router-dom";
import { ScreenMessage } from "@/components/molecules";
import { DeviceForm } from "@/components/organisms/DeviceForm/DeviceForm";
import { DeviceInfo } from "@/components/organisms/DeviceInfo/DeviceInfo";
import { CalibrationPanel } from "@/components/organisms/CalibrationPanel/CalibrationPanel";
import { Co2SettingsPanel } from "@/components/organisms/Co2SettingsPanel/Co2SettingsPanel";
import { useDevice } from "@/providers/AppProviders";
import {
  useTelemetry,
  type DeviceConfig,
  type Transport,
} from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { isDebugMode } from "@aquarium/view-model";
import "./Settings.scss";

export function Settings() {
  const t = useT();
  const { device, transport, setDevice, loading } = useDevice();
  const navigate = useNavigate();

  if (loading)
    return <ScreenMessage loading>{t("deviceInfo.checking")}</ScreenMessage>;

  return (
    <>
      <div className="settings-row">
        <DeviceForm
          device={device}
          onConnected={async (next) => {
            await setDevice(next);
            void navigate("/");
          }}
        />

        {device && transport ? (
          <DeviceSettings device={device} transport={transport} />
        ) : null}
      </div>

      <NotificationSettings ironVoxToken={device?.ironVoxToken} />

      {transport ? <Calibration transport={transport} /> : null}
    </>
  );
}

function DeviceSettings({
  device,
  transport,
}: {
  device: DeviceConfig;
  transport: Transport;
}) {
  const telemetry = useTelemetry(transport);

  return (
    <>
      <DeviceInfo device={device} transport={transport} />
      {telemetry.data ? (
        <Co2SettingsPanel
          transport={transport}
          locked={isDebugMode(telemetry.data)}
        />
      ) : null}
    </>
  );
}

function Calibration({ transport }: { transport: Transport }) {
  const telemetry = useTelemetry(transport);

  return (
    <CalibrationPanel transport={transport} locked={isDebugMode(telemetry.data)} />
  );
}
