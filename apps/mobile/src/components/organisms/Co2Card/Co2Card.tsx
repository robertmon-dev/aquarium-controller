import type { Co2MetricsDto, Transport } from "@aquarium/api-client";
import { screenStyles, spacing } from "@aquarium/theme";
import {
  co2OverrideDurations,
  co2Readings,
  co2View,
  formatDuration,
  latchMessage,
  useCo2Control,
} from "@aquarium/view-model";
import { useEffect, useRef, type ReactNode } from "react";
import { Text, View } from "react-native";
import { Alert, Button } from "@/components/atoms";
import { DurationPicker, MetricCard } from "@/components/molecules";
import { confirm } from "@/components/utility/confirm";
import { useT } from "@/i18n/use-locale";
import { Co2LockedCard } from "./Co2LockedCard";

export const Co2Card = ({
  transport,
  metrics,
  locked = false,
}: {
  transport: Transport;
  metrics: Co2MetricsDto;
  locked?: boolean;
}): ReactNode => {
  const t = useT();

  if (locked)
    return <Co2LockedCard metrics={co2Readings(co2View(metrics, null), t)} />;

  return <Co2CardContent transport={transport} metrics={metrics} />;
};

const Co2CardContent = ({
  transport,
  metrics,
}: {
  transport: Transport;
  metrics: Co2MetricsDto;
}): ReactNode => {
  const t = useT();
  const control = useCo2Control(transport, metrics, t);
  const latest = useRef(control);

  useEffect(() => {
    latest.current = control;
  });

  useEffect(() => {
    if (!control.confirmingClear) return;

    confirm({
      title: t("co2.confirmTitle"),
      message: t("co2.confirmBody"),
      confirmText: t("co2.confirmClear"),
      cancelText: t("common.cancel"),
      destructive: true,
      onConfirm: () => latest.current.clearLatch(),
      onCancel: () => latest.current.cancelClearLatch(),
    });
  }, [control.confirmingClear, t]);

  const { card, view, lockoutNotice } = control;

  return (
    <MetricCard
      title={card.title}
      status={card.status}
      statusLabel={card.statusLabel}
      metrics={card.metrics}
    >
      <View style={{ gap: spacing.sm, marginTop: spacing.sm }}>
        {view.available ? null : (
          <Alert variant="warning">{t("co2.unavailable")}</Alert>
        )}

        {view.phLatched ? (
          <Alert
            variant="danger"
            title={t("co2.latchTitle")}
            action={
              <Button
                variant="danger"
                size="sm"
                disabled={!control.canClearLatch}
                onPress={control.askClearLatch}
              >
                {t("co2.clearLatch")}
              </Button>
            }
          >
            {latchMessage(view.latch, t)}
          </Alert>
        ) : null}

        {view.fault ? <Alert variant="danger">{t("co2.fault")}</Alert> : null}

        {lockoutNotice ? (
          <Alert variant={lockoutNotice.variant}>{lockoutNotice.message}</Alert>
        ) : null}

        {control.remaining !== null ? (
          <Text style={screenStyles.mutedText}>
            {t("co2.overrideEndsIn", {
              remaining: formatDuration(control.remaining),
            })}
          </Text>
        ) : null}

        <DurationPicker
          selected={control.duration}
          onSelect={control.setDuration}
          choices={co2OverrideDurations(t)}
        />

        <View style={{ flexDirection: "row", gap: spacing.xs }}>
          <Button
            variant="primary"
            disabled={!control.canForceOn}
            onPress={control.forceOn}
            style={{ flex: 1 }}
          >
            {t("co2.forceOn")}
          </Button>
          <Button
            variant="outline"
            disabled={!control.canForceOff}
            onPress={control.forceOff}
            style={{ flex: 1 }}
          >
            {t("co2.forceOff")}
          </Button>
        </View>

        {view.mode === "auto" ? null : (
          <Button
            variant="ghost"
            fullWidth
            disabled={!control.canResume}
            onPress={control.resume}
          >
            {t("co2.resume")}
          </Button>
        )}

        <Button
          variant={view.manualLock ? "success" : "danger"}
          fullWidth
          disabled={!control.canToggleLock}
          onPress={control.toggleLock}
        >
          {view.manualLock ? t("co2.unlock") : t("co2.lock")}
        </Button>

        {control.failure ? (
          <Alert variant="danger" title={control.failure.title}>
            {control.failure.message}
          </Alert>
        ) : null}
      </View>
    </MetricCard>
  );
};
