import type { Transport } from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import { sectionActive, useDebugControl } from "@aquarium/view-model";
import type { ReactNode } from "react";
import { View } from "react-native";
import { Alert } from "@/components/atoms";
import { MetricCard, ScreenMessage } from "@/components/molecules";
import { useT } from "@/i18n/use-locale";
import { DebugRgbw } from "./DebugRgbw";
import { DebugSwitchRow } from "./DebugSwitchRow";
import { DebugToolbar } from "./DebugToolbar";
import { useInterlockConfirm } from "./use-interlock-confirm";

export const DebugPanel = ({
  transport,
}: {
  transport: Transport;
}): ReactNode => {
  const t = useT();
  const control = useDebugControl(transport, t);

  useInterlockConfirm(control);

  if (control.loading)
    return <ScreenMessage loading>{t("debug.loading")}</ScreenMessage>;

  return (
    <View style={{ gap: spacing.sm }}>
      <DebugToolbar control={control} />

      {control.interlocksEnabled ? null : (
        <Alert variant="danger" title={t("debug.interlocksOff")}>
          {t("debug.unprotected")}
        </Alert>
      )}

      {control.failure ? (
        <Alert variant="danger" title={t("debug.refused")}>
          {control.failure}
        </Alert>
      ) : null}

      {control.sections.map((section) => (
        <MetricCard
          key={section.group}
          title={section.title}
          status={sectionActive(section) ? "ok" : "off"}
          statusLabel={
            sectionActive(section) ? t("common.on") : t("common.off")
          }
        >
          {section.group === "rgbw" ? (
            <DebugRgbw
              rows={section.rows}
              disabled={control.busy}
              onCommit={control.setDuty}
            />
          ) : (
            section.rows.map((row) => (
              <DebugSwitchRow
                key={row.id}
                row={row}
                disabled={control.busy}
                onToggle={() => control.toggle(row)}
              />
            ))
          )}
        </MetricCard>
      ))}
    </View>
  );
};
