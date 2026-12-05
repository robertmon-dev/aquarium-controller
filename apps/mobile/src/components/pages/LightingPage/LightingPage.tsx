import { useTelemetry, type Transport } from "@aquarium/api-client";
import { screenStyles, spacing } from "@aquarium/theme";
import { isDebugMode } from "@aquarium/view-model";
import { ScrollView } from "react-native";
import { Alert } from "@/components/atoms";
import { ScreenMessage } from "@/components/molecules";
import { LightingControl } from "@/components/organisms";
import { DeviceGate } from "@/components/utility/DeviceGate";
import { useT } from "@/i18n/use-locale";
import type { ReactNode } from "react";

export const LightingPage = (): ReactNode => {
  return (
    <DeviceGate>
      {(transport) => <LightingContent transport={transport} />}
    </DeviceGate>
  );
};

function LightingContent({ transport }: { transport: Transport }) {
  const t = useT();
  const { data, isPending } = useTelemetry(transport);

  if (isPending)
    return <ScreenMessage loading>{t("lighting.loading")}</ScreenMessage>;
  if (!data) return <ScreenMessage>{t("common.noData")}</ScreenMessage>;
  if (isDebugMode(data))
    return (
      <Alert variant="info" style={{ margin: spacing.sm }}>
        {t("debug.unavailableHere")}
      </Alert>
    );

  return (
    <ScrollView
      style={screenStyles.page}
      contentContainerStyle={{ padding: spacing.sm, gap: spacing.sm }}
    >
      <LightingControl
        transport={transport}
        lighting={data.lighting}
        sumpLight={data.sump_light}
      />
    </ScrollView>
  );
}
