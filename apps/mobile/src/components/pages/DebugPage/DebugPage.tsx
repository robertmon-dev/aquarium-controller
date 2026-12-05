import type { Transport } from "@aquarium/api-client";
import { screenStyles, spacing } from "@aquarium/theme";
import { useRunMode } from "@aquarium/view-model";
import type { ReactNode } from "react";
import { ScrollView } from "react-native";
import { ScreenMessage } from "@/components/molecules";
import { DebugPanel } from "@/components/organisms";
import { DeviceGate } from "@/components/utility/DeviceGate";
import { useT } from "@/i18n/use-locale";

export const DebugPage = (): ReactNode => (
  <DeviceGate>
    {(transport) => <DebugContent transport={transport} />}
  </DeviceGate>
);

const DebugContent = ({ transport }: { transport: Transport }): ReactNode => {
  const t = useT();
  const runMode = useRunMode(transport);

  if (runMode === "pending")
    return <ScreenMessage loading>{t("debug.loading")}</ScreenMessage>;
  if (runMode === "normal")
    return <ScreenMessage>{t("debug.notDebug")}</ScreenMessage>;

  return (
    <ScrollView
      style={screenStyles.page}
      contentContainerStyle={{ padding: spacing.sm, gap: spacing.sm }}
    >
      <DebugPanel transport={transport} />
    </ScrollView>
  );
};
