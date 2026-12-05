import { spacing } from "@aquarium/theme";
import type { DebugControl } from "@aquarium/view-model";
import type { ReactNode } from "react";
import { View } from "react-native";
import { Button } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";

export const DebugToolbar = ({
  control,
}: {
  control: DebugControl;
}): ReactNode => {
  const t = useT();

  return (
    <View style={{ gap: spacing.sm }}>
      <Button
        variant="danger"
        size="lg"
        fullWidth
        disabled={control.busy}
        onPress={control.allOff}
      >
        {t("debug.allOff")}
      </Button>

      {control.interlocksEnabled ? (
        <Button
          variant="outline"
          fullWidth
          disabled={control.busy}
          onPress={control.askDisableInterlocks}
        >
          {t("debug.disableInterlocks")}
        </Button>
      ) : (
        <Button
          variant="success"
          fullWidth
          disabled={control.busy}
          onPress={control.enableInterlocks}
        >
          {t("debug.enableInterlocks")}
        </Button>
      )}
    </View>
  );
};
