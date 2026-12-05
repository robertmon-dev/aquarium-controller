import { colors, spacing } from "@aquarium/theme";
import { router, usePathname } from "expo-router";
import type { ReactNode } from "react";
import { View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { Alert, Button } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";

export const DebugBanner = (): ReactNode => {
  const t = useT();
  const pathname = usePathname();
  const insets = useSafeAreaInsets();

  return (
    <View
      style={{
        paddingTop: insets.top + spacing.xs,
        paddingHorizontal: spacing.sm,
        paddingBottom: spacing.xs,
        backgroundColor: colors.bgSurface,
      }}
    >
      <Alert
        variant="warning"
        title={t("debug.bannerTitle")}
        action={
          pathname === "/debug" ? null : (
            <Button
              variant="warning"
              size="sm"
              onPress={() => router.navigate("/debug")}
            >
              {t("debug.open")}
            </Button>
          )
        }
      >
        {t("debug.banner")}
      </Alert>
    </View>
  );
};
