import type { IncidentDto } from "@aquarium/api-client";
import { colors, screenStyles, spacing } from "@aquarium/theme";
import { activeDetail, incidentTitle, lastingSince, useNowS } from "@aquarium/view-model";
import Ionicons from "@expo/vector-icons/Ionicons";
import type { ReactNode } from "react";
import { Text, View } from "react-native";
import { Button } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";
import { diagnose, diagnosticsRoute } from "./use-diagnostics";

const ICONS = { critical: "alert-circle", warning: "warning", info: "information-circle" } as const;
const TONES = { critical: colors.danger, warning: colors.warning, info: colors.info } as const;

export const IncidentsActive = ({ incidents }: { incidents: IncidentDto[] }): ReactNode => {
  const t = useT();
  const nowS = useNowS(30_000);

  return (
    <View style={{ gap: spacing.xs }}>
      <Text accessibilityRole="header" style={screenStyles.mutedText}>
        {t("notifications.incidents.active")}
      </Text>
      {incidents.length === 0 ? (
        <Text style={screenStyles.mutedText}>{t("notifications.incidents.noneActive")}</Text>
      ) : (
        incidents.map((incident) => {
          const detail = activeDetail(incident, t);
          return (
            <View key={incident.id} style={{ flexDirection: "row", gap: spacing.sm, alignItems: "center" }}>
              <Ionicons
                name={ICONS[incident.severity]}
                size={20}
                color={TONES[incident.severity]}
                accessibilityRole="image"
                accessibilityLabel={t(`notifications.incidents.severity.${incident.severity}`)}
              />
              <View style={{ flex: 1, gap: spacing.xxs }}>
                <Text style={screenStyles.bodyText}>{incidentTitle(incident, t)}</Text>
                {detail ? <Text style={screenStyles.mutedText}>{detail}</Text> : null}
                <Text style={screenStyles.mutedText}>
                  {t("notifications.incidents.lasting", { duration: lastingSince(incident, nowS) })}
                </Text>
              </View>
              {diagnosticsRoute(incident.kind) !== null ? (
                <Button size="sm" variant="outline" onPress={() => diagnose(incident.kind)}>
                  {t("notifications.incidents.diagnostics")}
                </Button>
              ) : null}
            </View>
          );
        })
      )}
    </View>
  );
};
