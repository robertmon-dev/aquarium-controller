import { useT } from "@aquarium/i18n/use-locale";
import type { StatusTone } from "@aquarium/view-model";
import { StatusDot } from "@/components/atoms";
import "./StatusLegend.scss";

const TONES: readonly StatusTone[] = ["ok", "degraded", "off"];

export function StatusLegend() {
  const t = useT();

  return (
    <ul className="status-legend" aria-label={t("cards.legend.title")}>
      {TONES.map((tone) => (
        <li key={tone}>
          <StatusDot tone={tone} label={t(`cards.legend.${tone}`)} />
        </li>
      ))}
    </ul>
  );
}
