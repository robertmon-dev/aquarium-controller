import type { IncidentDto, IncidentStatus } from "@aquarium/api-client";
import { screenStyles, spacing } from "@aquarium/theme";
import { filterBySeverity, groupByDay, useNowS, type SeverityFilter } from "@aquarium/view-model";
import { useState, type ReactNode } from "react";
import { Text, View } from "react-native";
import { Chip } from "@/components/atoms";
import { useT } from "@/i18n/use-locale";
import { IncidentRow } from "./IncidentRow";

const FILTERS: readonly SeverityFilter[] = ["all", "critical", "warning"];

export const IncidentsHistory = ({
  incidents,
  busy,
  onMark,
}: {
  incidents: IncidentDto[];
  busy: boolean;
  onMark: (id: number, status: IncidentStatus) => void;
}): ReactNode => {
  const t = useT();
  const nowS = useNowS(60_000);
  const [filter, setFilter] = useState<SeverityFilter>("all");
  const days = groupByDay(
    filterBySeverity(incidents, filter),
    new Date(nowS * 1000),
    t,
  );

  return (
    <View style={{ gap: spacing.xs }}>
      <Text accessibilityRole="header" style={screenStyles.mutedText}>
        {t("notifications.incidents.history")}
      </Text>
      <View style={{ flexDirection: "row", gap: spacing.xs }}>
        {FILTERS.map((value) => (
          <Chip
            key={value}
            label={t(`notifications.incidents.filters.${value}`)}
            selected={filter === value}
            onPress={() => setFilter(value)}
          />
        ))}
      </View>
      {days.length === 0 ? (
        <Text style={screenStyles.mutedText}>{t("notifications.incidents.empty")}</Text>
      ) : (
        days.map((day) => (
          <View key={day.key} style={{ gap: spacing.xs }}>
            <Text style={screenStyles.mutedText}>{day.label}</Text>
            {day.incidents.map((incident) => (
              <IncidentRow
                key={incident.id}
                incident={incident}
                busy={busy}
                onMark={(status) => onMark(incident.id, status)}
              />
            ))}
          </View>
        ))
      )}
    </View>
  );
};
