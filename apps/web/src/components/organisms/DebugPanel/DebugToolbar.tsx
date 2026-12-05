import { useT } from "@aquarium/i18n/use-locale";
import type { DebugControl } from "@aquarium/view-model";
import { Power } from "lucide-react";
import { Button, SegmentedControl } from "@/components/atoms";

type Interlocks = "on" | "off";

export function DebugToolbar({ control }: { control: DebugControl }) {
  const t = useT();
  const selected: Interlocks = control.interlocksEnabled ? "on" : "off";

  function select(value: Interlocks) {
    if (value === selected) return;
    if (value === "off") control.askDisableInterlocks();
    else control.enableInterlocks();
  }

  return (
    <div className="debug__toolbar">
      <SegmentedControl
        segments={[
          { value: "on", label: t("debug.interlocksEnabled"), tone: "success" },
          { value: "off", label: t("debug.interlocksDisabled"), tone: "danger" },
        ]}
        selected={selected}
        onSelect={select}
        ariaLabel={t("debug.interlocks")}
        disabled={control.busy}
        fullWidth
      />

      <Button
        variant="danger"
        leftIcon={<Power size={16} />}
        disabled={control.busy}
        onClick={control.allOff}
        fullWidth
      >
        {t("debug.allOff")}
      </Button>
    </div>
  );
}
