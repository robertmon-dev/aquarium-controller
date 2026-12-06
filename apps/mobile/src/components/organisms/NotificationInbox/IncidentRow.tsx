import type { IncidentDto, IncidentStatus } from "@aquarium/api-client";
import { colors, screenStyles, spacing } from "@aquarium/theme";
import { historyDetail, incidentTitle } from "@aquarium/view-model";
import Ionicons from "@expo/vector-icons/Ionicons";
import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { Button } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";
import { diagnose, diagnosticsRoute } from "./use-diagnostics";

export const IncidentRow = ({
  incident,
  busy,
  onMark,
}: {
  incident: IncidentDto;
  busy: boolean;
  onMark: (status: IncidentStatus) => void;
}): ReactNode => {
  const t = useT();
  const unread = incident.status === "unread";
  const title = incidentTitle(incident, t);

  return (
    <View style={{ flexDirection: "row", gap: spacing.xs, alignItems: "center" }}>
      <View
        accessibilityElementsHidden
        importantForAccessibility="no-hide-descendants"
        style={{
          width: 8,
          height: 8,
          borderRadius: 4,
          backgroundColor: unread ? colors.primary : "transparent",
        }}
      />
      <View style={{ flex: 1, gap: spacing.xxs }}>
        <Text
          accessibilityLabel={unread ? `${t("notifications.incidents.unread")}, ${title}` : title}
          style={unread ? screenStyles.bodyText : screenStyles.mutedText}
        >
          {title}
        </Text>
        <Text style={screenStyles.mutedText}>{historyDetail(incident, t)}</Text>
      </View>
      <View style={{ flexDirection: "row", gap: spacing.xs }}>
        {unread ? (
          <Button
            size="sm"
            variant="ghost"
            isIcon
            hitSlop={6}
            disabled={busy}
            accessibilityLabel={t("notifications.incidents.markRead")}
            onPress={() => onMark("read")}
          >
            <Ionicons name="checkmark" size={18} color={colors.textMain} />
          </Button>
        ) : null}
        <Button
          size="sm"
          variant="ghost"
          isIcon
          hitSlop={6}
          disabled={busy}
          accessibilityLabel={t("notifications.incidents.archive")}
          onPress={() => onMark("archived")}
        >
          <Ionicons name="archive-outline" size={18} color={colors.textMain} />
        </Button>
        {diagnosticsRoute(incident.kind) !== null ? (
          <Button
            size="sm"
            variant="ghost"
            isIcon
            hitSlop={6}
            accessibilityLabel={t("notifications.incidents.diagnostics")}
            onPress={() => diagnose(incident.kind)}
          >
            <Ionicons name="medkit-outline" size={18} color={colors.textMain} />
          </Button>
        ) : null}
      </View>
    </View>
  );
};
