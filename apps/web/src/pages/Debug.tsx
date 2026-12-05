import type { Transport } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { useRunMode } from "@aquarium/view-model";
import { ScreenMessage } from "@/components/molecules";
import { DebugPanel } from "@/components/organisms/DebugPanel/DebugPanel";
import { DeviceGate } from "@/components/utility/DeviceGate";

export function Debug() {
  return (
    <DeviceGate>
      {(transport) => <DebugContent transport={transport} />}
    </DeviceGate>
  );
}

function DebugContent({ transport }: { transport: Transport }) {
  const t = useT();
  const runMode = useRunMode(transport);

  if (runMode === "pending")
    return <ScreenMessage loading>{t("debug.loading")}</ScreenMessage>;
  if (runMode === "normal")
    return <ScreenMessage>{t("debug.notDebug")}</ScreenMessage>;

  return <DebugPanel transport={transport} />;
}
