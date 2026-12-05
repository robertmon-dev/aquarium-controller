import type { Transport } from "@aquarium/api-client";
import { useT } from "@aquarium/i18n/use-locale";
import { sectionActive, useDebugControl } from "@aquarium/view-model";
import { Alert } from "@/components/atoms";
import {
  ConfirmDialog,
  MetricCard,
  ScreenMessage,
} from "@/components/molecules";
import { DebugRgbw } from "./DebugRgbw";
import { DebugSwitchRow } from "./DebugSwitchRow";
import { DebugToolbar } from "./DebugToolbar";
import "./DebugPanel.scss";

export function DebugPanel({ transport }: { transport: Transport }) {
  const t = useT();
  const control = useDebugControl(transport, t);

  if (control.loading)
    return <ScreenMessage loading>{t("debug.loading")}</ScreenMessage>;

  return (
    <div className="debug">
      <DebugToolbar control={control} />

      {control.interlocksEnabled ? null : (
        <Alert variant="danger" title={t("debug.interlocksOff")}>
          {t("debug.unprotected")}
        </Alert>
      )}

      {control.failure ? (
        <Alert variant="danger" title={t("debug.refused")}>
          {control.failure}
        </Alert>
      ) : null}

      <div className="debug__sections">
        {control.sections.map((section) => (
          <MetricCard
            key={section.group}
            title={section.title}
            status={sectionActive(section) ? "ok" : "off"}
            statusLabel={
              sectionActive(section) ? t("common.on") : t("common.off")
            }
          >
            {section.group === "rgbw" ? (
              <DebugRgbw
                rows={section.rows}
                disabled={control.busy}
                onCommit={control.setDuty}
              />
            ) : (
              section.rows.map((row) => (
                <DebugSwitchRow
                  key={row.id}
                  row={row}
                  disabled={control.busy}
                  onToggle={() => control.toggle(row)}
                />
              ))
            )}
          </MetricCard>
        ))}
      </div>

      <ConfirmDialog
        open={control.confirming}
        title={t("debug.confirmTitle")}
        message={t("debug.confirmBody")}
        confirmText={t("debug.confirmDisable")}
        cancelText={t("common.cancel")}
        variant="danger"
        isLoading={control.busy}
        onCancel={control.cancelDisable}
        onConfirm={control.confirmDisable}
      />
    </div>
  );
}
