import type { RgbwId } from "@aquarium/api-client";
import type { DebugRow } from "@aquarium/view-model";
import { DebugRgbwSlider } from "./DebugRgbwSlider";
import "@/components/molecules/ChannelSliders/ChannelSliders.scss";

export function DebugRgbw({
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
}) {
  return (
    <div className="sliders">
      {rows.map((row) => (
        <DebugRgbwSlider
          key={row.id}
          row={row}
          disabled={disabled}
          onCommit={onCommit}
        />
      ))}
    </div>
  );
}
