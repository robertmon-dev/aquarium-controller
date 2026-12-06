import type { IncidentKind } from "@aquarium/api-client";
import { diagnosticsTarget, useDebugMode, type DiagnosticsTarget } from "@aquarium/view-model";
import { useNavigate } from "react-router-dom";
import { useDevice } from "@/providers/AppProviders";

const ROUTES: Record<DiagnosticsTarget, string> = {
  settings: "/settings",
  history: "/history",
  dashboard: "/",
  debug: "/debug",
};

export function useDiagnostics() {
  const navigate = useNavigate();
  const { transport } = useDevice();
  const debug = useDebugMode(transport);

  return (kind: IncidentKind): (() => void) | null => {
    const target = diagnosticsTarget(kind);
    if (target === "debug" && !debug) return null;
    const route = ROUTES[target];
    return () => void navigate(route);
  };
}
