import type {
  LightingMetricsDto,
  SumpLightStatus,
  Transport,
} from "@aquarium/api-client";
import { spacing } from "@aquarium/theme";
import {
  formatChannelLevels,
  formatDuration,
  lightingRefusal,
  useOverrideControl,
} from "@aquarium/view-model";
import { useEffect, useRef } from "react";
import { View } from "react-native";
import { Alert, Button, Meter } from "@/components/atoms";
import {
  ChannelSliders,
  DurationPicker,
  MetricCard,
  ProfilePicker,
} from "@/components/molecules";
import { confirm } from "@/components/utility/confirm";
import { useT } from "@/i18n/use-locale";
import type { ReactNode } from "react";
import { SumpLightToggle } from "./SumpLightToggle";

export const LightingControl = ({
  transport,
  lighting,
  sumpLight,
}: {
  transport: Transport;
  lighting: LightingMetricsDto;
  sumpLight: SumpLightStatus | undefined;
}): ReactNode => {
  const t = useT();
  const control = useOverrideControl(transport, lighting);
  const { confirming } = control.state;

  const latest = useRef(control);

  useEffect(() => {
    latest.current = control;
  });

  useEffect(() => {
    if (!confirming) return;

    confirm({
      title: t("lighting.restore"),
      message: t("lighting.schedulePaused"),
      confirmText: t("lighting.restore"),
      cancelText: t("common.cancel"),
      onConfirm: () => latest.current.restore(),
      onCancel: () => latest.current.cancelRestore(),
    });
  }, [confirming, t]);

  return (
    <View style={{ gap: spacing.sm }}>
      {control.active ? (
        <Alert
          variant="warning"
          title={t("lighting.manualActive")}
          action={
            <Button
              variant="warning"
              disabled={control.busy}
              onPress={control.confirmRestore}
            >
              {t("lighting.restore")}
            </Button>
          }
        >
          {control.remaining === null
            ? t("lighting.schedulePaused")
            : t("lighting.manualBody", {
                remaining: formatDuration(control.remaining),
              })}
        </Alert>
      ) : null}

      {control.failure ? (
        <Alert variant="danger" title={t("lighting.refused")}>
          {lightingRefusal(control.failure, t)}
        </Alert>
      ) : null}

      {lighting.available ? (
        <MetricCard
          title={t("lighting.currentState")}
          status={control.active ? "degraded" : "ok"}
          statusLabel={
            control.active ? t("lighting.override") : t("lighting.onSchedule")
          }
          metrics={[
            {
              label: t("lighting.profile"),
              value: control.manualChannels
                ? t("lighting.custom")
                : t(`profiles.${lighting.profile}`),
            },
            {
              label: t("lighting.channels"),
              value: formatChannelLevels(lighting.channels),
            },
          ]}
        >
          {control.remaining !== null &&
          control.total !== null &&
          control.total > 0 ? (
            <Meter
              value={control.remaining / control.total}
              label={t("lighting.expiresIn")}
              valueText={formatDuration(control.remaining)}
            />
          ) : null}
        </MetricCard>
      ) : (
        <MetricCard
          title={t("lighting.currentState")}
          status="off"
          statusLabel={t("common.noData")}
        >
          <Alert variant="warning">{t("lighting.unavailable")}</Alert>
        </MetricCard>
      )}

      <MetricCard
        title={t("lighting.override")}
        status="ok"
        statusLabel={control.busy ? t("lighting.sending") : t("lighting.ready")}
      >
        <View style={{ gap: spacing.sm }}>
          <DurationPicker
            selected={control.state.duration}
            onSelect={control.setDuration}
          />

          <ProfilePicker
            selected={control.selectedProfile}
            disabled={control.busy}
            onSelect={control.pickProfile}
          />

          <ChannelSliders
            levels={control.state.levels}
            disabled={control.busy}
            onCommit={control.commitLevels}
          />
        </View>
      </MetricCard>

      <SumpLightToggle transport={transport} status={sumpLight} />
    </View>
  );
};
