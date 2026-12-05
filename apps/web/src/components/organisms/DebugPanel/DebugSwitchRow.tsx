import { useT } from "@aquarium/i18n/use-locale";
import {
  canSwitch,
  formatDuration,
  useCountdown,
  type DebugRow,
} from "@aquarium/view-model";
import { useId } from "react";
import { Button } from "@/components/atoms";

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

      <Button
        className="debug-row__switch"
        size="sm"
        variant={row.on ? "primary" : "outline"}
        aria-label={row.label}
        aria-pressed={row.on}
        aria-describedby={row.reason ? reasonId : undefined}
        disabled={disabled || !canSwitch(row)}
        onClick={onToggle}
      >
        {row.on ? t("common.on") : t("common.off")}
      </Button>
    </div>
  );
}
