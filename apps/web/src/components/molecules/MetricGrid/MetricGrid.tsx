import type { ReactNode, Ref } from "react";
import "./MetricGrid.scss";

export function MetricGrid({ children, ref }: { children: ReactNode; ref?: Ref<HTMLDivElement> }) {
  return (
    <div ref={ref} className="metric-grid">
      {children}
    </div>
  );
}
