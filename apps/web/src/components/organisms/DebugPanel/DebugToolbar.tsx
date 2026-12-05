import { useT } from "@aquarium/i18n/use-locale";
import type { DebugControl } from "@aquarium/view-model";
import { Power, ShieldCheck, ShieldOff } from "lucide-react";
import { Button } from "@/components/atoms";

export function DebugToolbar({ control }: { control: DebugControl }) {
  const t = useT();

  return (
    <div className="debug__toolbar">
      <Button
        variant="danger"
        size="lg"
        leftIcon={<Power size={16} />}
        disabled={control.busy}
        onClick={control.allOff}
      >
        {t("debug.allOff")}
      </Button>

      {control.interlocksEnabled ? (
        <Button
          variant="outline"
          leftIcon={<ShieldOff size={16} />}
          disabled={control.busy}
          onClick={control.askDisableInterlocks}
        >
          {t("debug.disableInterlocks")}
        </Button>
      ) : (
        <Button
          variant="success"
          leftIcon={<ShieldCheck size={16} />}
          disabled={control.busy}
          onClick={control.enableInterlocks}
        >
          {t("debug.enableInterlocks")}
        </Button>
      )}
    </div>
  );
}
