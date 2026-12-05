import { screenStyles, spacing } from "@aquarium/theme";
import {
  canSwitch,
  formatDuration,
  useCountdown,
  type DebugRow,
} from "@aquarium/view-model";
import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { Button } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";
import { DebugReason } from "./DebugReason";

export const DebugSwitchRow = ({
  row,
  disabled,
  onToggle,
}: {
  row: DebugRow;
  disabled: boolean;
  onToggle: () => void;
}): ReactNode => {
  const t = useT();
  const remaining = useCountdown(row.on ? row.remainingS : null);
  const blocked = !canSwitch(row);

  return (
    <View
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: spacing.sm,
        paddingVertical: spacing.xs,
      }}
    >
      <View style={{ flex: 1, gap: spacing.xxs }}>
        <Text style={blocked ? screenStyles.mutedText : screenStyles.bodyText}>
          {row.label}
        </Text>
        {remaining !== null ? (
          <Text style={screenStyles.mutedText}>
            {t("debug.switchesOffIn")} {formatDuration(remaining)}
          </Text>
        ) : null}
        <DebugReason reason={row.reason} />
      </View>

      <Button
        size="sm"
        variant={row.on ? "primary" : "outline"}
        accessibilityRole="switch"
        accessibilityLabel={row.label}
        accessibilityHint={row.reason ?? undefined}
        accessibilityState={{ checked: row.on, disabled: disabled || blocked }}
        disabled={disabled || blocked}
        onPress={onToggle}
      >
        {row.on ? t("common.on") : t("common.off")}
      </Button>
    </View>
  );
};
