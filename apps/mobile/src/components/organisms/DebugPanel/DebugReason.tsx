import { colors, screenStyles } from "@aquarium/theme";
import type { ReactNode } from "react";
import { Text } from "react-native";

export const DebugReason = ({
  reason,
}: {
  reason: string | null;
}): ReactNode =>
  reason ? (
    <Text style={[screenStyles.bodyText, { color: colors.danger }]}>
      {reason}
    </Text>
  ) : null;
