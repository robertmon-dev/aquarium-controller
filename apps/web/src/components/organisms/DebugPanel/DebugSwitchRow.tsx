import { useT } from "@aquarium/i18n/use-locale";
import {
  canSwitch,
  formatDuration,
  useCountdown,
  type DebugRow,
} from "@aquarium/view-model";
import { useId } from "react";
import { SegmentedControl } from "@/components/atoms";

export function DebugSwitchRow({
  row,
  disabled,
  onToggle,
}: {
  row: DebugRow;
  disabled: boolean;
  onToggle: () => void;
}) {
  const t = useT();
  const reasonId = useId();
  const remaining = useCountdown(row.on ? row.remainingS : null);

  return (
    <div className={`debug-row debug-row--${row.state}`}>
      <span className="debug-row__label">{row.label}</span>

      {remaining !== null ? (
        <span className="debug-row__timer">
          {t("debug.switchesOffIn")} {formatDuration(remaining)}
        </span>
      ) : null}

      {row.reason ? (
        <span className="debug-row__reason" id={reasonId}>
          {row.reason}
        </span>
      ) : null}

      <div className="debug-row__switch">
        <SegmentedControl
          size="sm"
          segments={[
            { value: "off", label: t("common.off") },
            { value: "on", label: t("common.on"), tone: "success" },
          ]}
          selected={row.on ? "on" : "off"}
          onSelect={(value) => {
            if ((value === "on") !== row.on) onToggle();
          }}
          ariaLabel={row.label}
          describedBy={row.reason ? reasonId : undefined}
          disabled={disabled || !canSwitch(row)}
        />
      </div>
    </div>
  );
}
