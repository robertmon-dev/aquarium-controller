import type { RgbwId } from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import type { DebugRow } from "@aquarium/view-model";
import type { ReactNode } from "react";
import { View } from "react-native";
import { DebugRgbwSlider } from "./DebugRgbwSlider";

export const DebugRgbw = ({
  rows,
  disabled,
  onCommit,
}: {
  rows: DebugRow[];
  disabled: boolean;
  onCommit: (
    channel: RgbwId,
    dutyPercent: number,
    onSettled: () => void,
  ) => void;
}): ReactNode => (
  <View style={{ gap: spacing.xs }}>
    {rows.map((row) => (
      <DebugRgbwSlider
        key={row.id}
        row={row}
        disabled={disabled}
        onCommit={onCommit}
      />
    ))}
  </View>
);
