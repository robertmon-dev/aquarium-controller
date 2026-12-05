import type { RgbwId } from "@aquarium/api-client";
import { canSwitch, rgbwChannel, type DebugRow } from "@aquarium/view-model";
import { useState, type ReactNode } from "react";
import { View } from "react-native";
import { Slider } from "@/components/atoms";
import { DebugReason } from "./DebugReason";

export const DebugRgbwSlider = ({
  row,
  disabled,
  onCommit,
}: {
  row: DebugRow;
  disabled: boolean;
  onCommit: (
    channel: RgbwId,
    dutyPercent: number,
    onSettled: () => void,
  ) => void;
}): ReactNode => {
  const [draft, setDraft] = useState<number | null>(null);

  const commit = (value: number) => {
    const channel = rgbwChannel(row.id);
    const level = Math.round(value);
    if (draft !== null || channel === null || level === row.dutyPercent)
      return;

    setDraft(level);
    onCommit(channel, level, () => setDraft(null));
  };

  return (
    <View>
      <Slider
        label={row.label}
        value={draft ?? row.dutyPercent ?? 0}
        disabled={disabled || draft !== null || !canSwitch(row)}
        accessibilityHint={row.reason ?? undefined}
        onCommit={commit}
      />
      <DebugReason reason={row.reason} />
    </View>
  );
};
