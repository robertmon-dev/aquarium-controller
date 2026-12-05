import type { RgbwId } from "@aquarium/api-client";
import {
  canSwitch,
  formatPercent,
  rgbwChannel,
  type DebugRow,
} from "@aquarium/view-model";
import { useId, useState } from "react";

interface Draft {
  value: number;
  sent: boolean;
}

export function DebugRgbwSlider({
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
}) {
  const reasonId = useId();
  const [draft, setDraft] = useState<Draft | null>(null);
  const value = draft?.value ?? row.dutyPercent ?? 0;

  const commit = () => {
    const channel = rgbwChannel(row.id);
    if (draft === null || draft.sent || channel === null) return;

    if (draft.value === row.dutyPercent) {
      setDraft(null);
      return;
    }

    setDraft({ value: draft.value, sent: true });
    onCommit(channel, draft.value, () => setDraft(null));
  };

  return (
    <div className={`debug-row debug-row--${row.state}`}>
      <label className="sliders__row">
        <span className="sliders__label">{row.label}</span>
        <input
          className="sliders__input"
          type="range"
          min={0}
          max={100}
          step={1}
          aria-label={row.label}
          aria-describedby={row.reason ? reasonId : undefined}
          value={value}
          disabled={disabled || !canSwitch(row)}
          onChange={(event) =>
            setDraft({ value: Number(event.target.value), sent: false })
          }
          onPointerUp={commit}
          onKeyUp={commit}
          onBlur={commit}
        />
        <span className="sliders__value">{formatPercent(value)}</span>
      </label>

      {row.reason ? (
        <span className="debug-row__reason" id={reasonId}>
          {row.reason}
        </span>
      ) : null}
    </div>
  );
}
