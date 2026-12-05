import { createClient, queryKeys, type Transport } from "@aquarium/api-client";
import { useQuery } from "@tanstack/react-query";
import { runModeState, type RunModeState } from "./debug";

const NO_DEVICE = ["telemetry", "none"] as const;

export function useRunMode(transport: Transport | null): RunModeState {
  const { data, isPending } = useQuery({
    queryKey: transport ? queryKeys.telemetry(transport.device) : NO_DEVICE,
    queryFn: () => createClient(transport as Transport).telemetry(),
    enabled: transport !== null,
    staleTime: 5_000,
  });

  return runModeState({
    connected: transport !== null,
    snapshot: data,
    pending: isPending,
  });
}

export function useDebugMode(transport: Transport | null): boolean {
  return useRunMode(transport) === "debug";
}
