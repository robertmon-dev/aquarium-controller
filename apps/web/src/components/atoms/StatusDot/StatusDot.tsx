import type { StatusTone } from "@aquarium/view-model";
import { bem } from "@/components/utility/bem";
import "./StatusDot.scss";

export interface StatusDotProps {
  tone: StatusTone;
  label?: string;
  dotOnly?: boolean;
}

export function StatusDot({ tone, label, dotOnly = false }: StatusDotProps) {
  const dot = <span className={bem("status-dot", [tone])} aria-hidden="true" />;

  if (dotOnly && label)
    return (
      <span className="status status--dot-only" tabIndex={0} data-tooltip={label}>
        {dot}
        <span className="status__hidden">{label}</span>
      </span>
    );

  return (
    <span className="status">
      {dot}
      {label ? (
        <span className={bem("status-label", [tone])}>{label}</span>
      ) : null}
    </span>
  );
}
