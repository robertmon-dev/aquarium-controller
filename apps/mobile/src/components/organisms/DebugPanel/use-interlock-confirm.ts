import type { DebugControl } from "@aquarium/view-model";
import { useEffect, useRef } from "react";
import { confirm } from "@/components/utility/confirm";
import { useT } from "@/i18n/use-locale";

export const useInterlockConfirm = (control: DebugControl): void => {
  const t = useT();
  const latest = useRef(control);

  useEffect(() => {
    latest.current = control;
  });

  useEffect(() => {
    if (!control.confirming) return;

    confirm({
      title: t("debug.confirmTitle"),
      message: t("debug.confirmBody"),
      confirmText: t("debug.confirmDisable"),
      cancelText: t("common.cancel"),
      destructive: true,
      onConfirm: () => latest.current.confirmDisable(),
      onCancel: () => latest.current.cancelDisable(),
    });
  }, [control.confirming, t]);
};
