import type { IncidentKind } from "@aquarium/api-client";
import { diagnosticsTarget, type DiagnosticsTarget } from "@aquarium/view-model";
import { router, type Href } from "expo-router";

const ROUTES: Record<DiagnosticsTarget, Href | null> = {
  settings: null,
  history: "/",
  dashboard: "/",
  debug: "/debug",
};

export function diagnosticsRoute(kind: IncidentKind): Href | null {
  return ROUTES[diagnosticsTarget(kind)];
}

export function diagnose(kind: IncidentKind): void {
  const route = diagnosticsRoute(kind);
  if (route !== null) router.navigate(route);
}
