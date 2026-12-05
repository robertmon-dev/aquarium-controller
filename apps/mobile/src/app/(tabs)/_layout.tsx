import { colors, screenStyles, typography } from "@aquarium/theme";
import Ionicons from "@expo/vector-icons/Ionicons";
import { Tabs } from "expo-router";
import { View, type ColorValue } from "react-native";
import { Badge } from "@/components/atoms";
import { DebugBanner } from "@/components/molecules";
import { useDevice } from "@/components/utility/app-providers";
import {
  streamBadge,
  useDebugMode,
  useTelemetryStream,
} from "@aquarium/view-model";
import { useT } from "@/i18n/use-locale";

function iconColor(color: ColorValue | undefined): string {
  return typeof color === "string" ? color : colors.textMuted;
}

export default function TabsLayout() {
  const t = useT();
  const { transport } = useDevice();
  const stream = useTelemetryStream(transport);
  const badge = streamBadge(stream.status, t);
  const debug = useDebugMode(transport);

  return (
    <View style={[screenStyles.page, { flex: 1 }]}>
      {debug ? <DebugBanner /> : null}
      <Tabs
        screenOptions={{
          headerStyle: screenStyles.navigation.header,
          headerTintColor: colors.textMain,
          headerTitleStyle: { fontWeight: typography.weight.bold },
          ...(debug ? { headerStatusBarHeight: 0 } : {}),
          headerRight: () => (
            <Badge
              variant={badge.variant}
              style={{ marginRight: 12, alignSelf: "center" }}
            >
              {badge.label}
            </Badge>
          ),
          sceneStyle: screenStyles.page,
          tabBarStyle: screenStyles.navigation.tabBar,
          tabBarActiveTintColor: colors.primary,
          tabBarInactiveTintColor: colors.textMuted,
        }}
      >
        <Tabs.Screen
          name="index"
          options={{
            title: t("tabs.telemetry"),
            tabBarIcon: ({ color, size }) => (
              <Ionicons name="pulse" color={iconColor(color)} size={size} />
            ),
          }}
        />
        <Tabs.Screen
          name="lighting"
          options={{
            title: t("tabs.lighting"),
            tabBarIcon: ({ color, size }) => (
              <Ionicons name="sunny" color={iconColor(color)} size={size} />
            ),
          }}
        />
        <Tabs.Screen
          name="settings"
          options={{
            title: t("tabs.device"),
            tabBarIcon: ({ color, size }) => (
              <Ionicons
                name="hardware-chip"
                color={iconColor(color)}
                size={size}
              />
            ),
          }}
        />
        <Tabs.Screen
          name="debug"
          options={{
            title: t("tabs.debug"),
            ...(debug ? {} : { href: null }),
            tabBarIcon: ({ color, size }) => (
              <Ionicons name="construct" color={iconColor(color)} size={size} />
            ),
          }}
        />
      </Tabs>
    </View>
  );
}
