import type { Co2MetricsDto, Transport } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import {
  co2Readings,
  co2View,
  latchMessage,
  useCo2Control,
} from "@aquarium/view-model";
import { Alert, Button } from "@/components/atoms";
import { ConfirmDialog, MetricCard } from "@/components/molecules";
import { Co2LockedCard } from "./Co2LockedCard";
import { Co2Override } from "./Co2Override";
import "./Co2Card.scss";

export function Co2Card({
  transport,
  metrics,
  locked = false,
}: {
  transport: Transport;
  metrics: Co2MetricsDto;
  locked?: boolean;
}) {
  const t = useT();

  if (locked)
    return (
      <Co2LockedCard
        metrics={co2Readings(co2View(metrics, null), t)}
        dotOnly
      />
    );

  return <Co2CardContent transport={transport} metrics={metrics} />;
}

function Co2CardContent({
  transport,
  metrics,
}: {
  transport: Transport;
  metrics: Co2MetricsDto;
}) {
  const t = useT();
  const control = useCo2Control(transport, metrics, t);
  const { card, view, lockoutNotice } = control;

  return (
    <MetricCard
      title={card.title}
      status={card.status}
      statusLabel={card.statusLabel}
      metrics={card.metrics}
    >
      <div className="co2">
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
                onClick={control.askClearLatch}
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

        <Co2Override control={control} />

        <Button
          variant={view.manualLock ? "success" : "danger"}
          aria-pressed={view.manualLock}
          disabled={!control.canToggleLock}
          onClick={control.toggleLock}
        >
          {view.manualLock ? t("co2.unlock") : t("co2.lock")}
        </Button>

        {control.failure ? (
          <Alert variant="danger" title={control.failure.title}>
            {control.failure.message}
          </Alert>
        ) : null}
      </div>

      <ConfirmDialog
        open={control.confirmingClear}
        title={t("co2.confirmTitle")}
        message={t("co2.confirmBody")}
        confirmText={t("co2.confirmClear")}
        cancelText={t("common.cancel")}
        variant="danger"
        isLoading={control.busy}
        onCancel={control.cancelClearLatch}
        onConfirm={control.clearLatch}
      />
    </MetricCard>
  );
}
